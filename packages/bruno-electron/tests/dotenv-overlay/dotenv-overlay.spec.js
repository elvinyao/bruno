const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

// One backing object per test file, shared by every Store instance, so a fresh module registry
// behaves like an app restart that reads the same JSON file.
const mockStoreData = {};
jest.mock('electron', () => ({ app: { getPath: () => require('node:os').tmpdir() }, dialog: {}, ipcMain: { handle: jest.fn() } }));
jest.mock('electron-store', () =>
  jest.fn().mockImplementation(({ name }) => {
    mockStoreData[name] = mockStoreData[name] || {};
    const data = mockStoreData[name];
    return {
      get: (key, defaultValue) => (key in data ? data[key] : defaultValue),
      set: (key, value) => {
        data[key] = value;
      }
    };
  })
);

const UID = 'collection-uid';

const loadModules = () => {
  let modules;
  jest.isolateModules(() => {
    modules = {
      watcher: require('../../src/app/dotenv-watcher'),
      overlay: require('../../src/app/dotenv-overlay'),
      ipc: require('../../src/ipc/dotenv-overlay'),
      processEnv: require('../../src/store/process-env')
    };
  });
  return modules;
};

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const waitFor = async (predicate, description) => {
  const deadline = Date.now() + 10000;
  while (Date.now() < deadline) {
    if (predicate()) return;
    await sleep(25);
  }
  throw new Error(`Timed out waiting for ${description}`);
};

describe('switchable .env overlay', () => {
  let collectionPath;
  let win;
  let modules;

  const write = (filename, content) => fs.writeFileSync(path.join(collectionPath, filename), content);
  const env = () => modules.processEnv.getProcessEnvVars(UID);
  const fileUpdates = () => win.webContents.send.mock.calls.filter(([channel]) => channel === 'main:dotenv-file-update');
  const processEnvUpdates = () =>
    win.webContents.send.mock.calls.filter(([channel]) => channel === 'main:process-env-update').map(([, payload]) => payload);
  const lastProcessEnvUpdate = () => processEnvUpdates()[processEnvUpdates().length - 1];
  const seen = (filename, exists = true) => fileUpdates().some(([, p]) => p.filename === filename && p.exists === exists);

  const mount = async (filenames) => {
    modules.watcher.addCollectionWatcher(win, collectionPath, UID);
    await waitFor(() => filenames.every((f) => seen(f)), `watcher to report ${filenames.join(', ')}`);
  };

  beforeEach(() => {
    for (const key of Object.keys(mockStoreData)) delete mockStoreData[key];
    collectionPath = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'bruno-dotenv.overlay-')));
    win = { isDestroyed: () => false, webContents: { send: jest.fn() } };
    modules = loadModules();
    write('.env', 'TOKEN=shared\nBASE=https://api.test\n');
    write('.env.alice', 'TOKEN=alice-token\n');
    write('.env.bob', 'TOKEN=bob-token\nUSER=bob\n');
  });

  afterEach(async () => {
    await modules.watcher.closeAll();
    fs.rmSync(collectionPath, { recursive: true, force: true, maxRetries: 3, retryDelay: 50 });
  });

  it('leaves process env as upstream builds it when nothing is picked', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);

    expect(env()).toMatchObject({ TOKEN: 'shared', BASE: 'https://api.test' });
    expect(env().USER).toBe(process.env.USER);
    expect(processEnvUpdates()).toEqual([]);
    expect(modules.ipc.getDotEnvOverlay(collectionPath)).toBeNull();
  });

  it('layers the picked file over .env and tells the renderer the merged values', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);

    modules.ipc.setDotEnvOverlay(win, collectionPath, '.env.bob');

    expect(env()).toMatchObject({ TOKEN: 'bob-token', USER: 'bob', BASE: 'https://api.test' });
    expect(lastProcessEnvUpdate()).toEqual({
      collectionUid: UID,
      processEnvVariables: { TOKEN: 'bob-token', USER: 'bob', BASE: 'https://api.test' }
    });

    modules.ipc.setDotEnvOverlay(win, collectionPath, '.env.alice');
    expect(env()).toMatchObject({ TOKEN: 'alice-token', BASE: 'https://api.test' });
    expect(env().USER).toBe(process.env.USER);

    modules.ipc.setDotEnvOverlay(win, collectionPath, null);
    expect(env().TOKEN).toBe('shared');
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ TOKEN: 'shared', BASE: 'https://api.test' });
    expect(modules.ipc.getDotEnvOverlay(collectionPath)).toBeNull();
  });

  it('follows edits to the picked file and to .env', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    modules.ipc.setDotEnvOverlay(win, collectionPath, '.env.alice');

    write('.env.alice', 'TOKEN=alice-rotated\n');
    await waitFor(() => env().TOKEN === 'alice-rotated', 'the edited overlay');
    expect(lastProcessEnvUpdate().processEnvVariables.TOKEN).toBe('alice-rotated');

    write('.env', 'TOKEN=shared\nBASE=https://staging.test\n');
    await waitFor(() => env().BASE === 'https://staging.test', 'the edited .env');
    await waitFor(
      () => lastProcessEnvUpdate().processEnvVariables.BASE === 'https://staging.test',
      'the merged update after the .env edit'
    );
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ TOKEN: 'alice-rotated', BASE: 'https://staging.test' });
    expect(env().TOKEN).toBe('alice-rotated');
  });

  it('keeps the choice when the picked file is deleted and re-applies it when the file returns', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    modules.ipc.setDotEnvOverlay(win, collectionPath, '.env.alice');

    fs.unlinkSync(path.join(collectionPath, '.env.alice'));
    await waitFor(() => env().TOKEN === 'shared', 'the overlay to clear');
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ TOKEN: 'shared', BASE: 'https://api.test' });
    expect(modules.ipc.getDotEnvOverlay(collectionPath)).toBe('.env.alice');

    write('.env.alice', 'TOKEN=alice-again\n');
    await waitFor(() => env().TOKEN === 'alice-again', 'the overlay to come back');
  });

  it('rejects names that are not a .env.<name> file of an open collection', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    const set = (collection, filename) => () => modules.ipc.setDotEnvOverlay(win, collection, filename);

    expect(set(collectionPath, '.env')).toThrow('not a .env.<name> file');
    expect(set(collectionPath, '.env.carol')).toThrow('not a .env.<name> file');
    expect(set(collectionPath, '../.env.alice')).toThrow('not a .env.<name> file');
    expect(set(collectionPath, 'secrets.txt')).toThrow('not a .env.<name> file');
    expect(set(collectionPath, 42)).toThrow('must be a string or null');
    expect(set(path.join(collectionPath, 'nested'), '.env.alice')).toThrow('not open');
    expect(set(undefined, '.env.alice')).toThrow('collection path is required');

    expect(env().TOKEN).toBe('shared');
    expect(modules.ipc.getDotEnvOverlay(collectionPath)).toBeNull();
  });

  it('restores the choice after a restart', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    modules.ipc.setDotEnvOverlay(win, collectionPath, '.env.bob');
    await modules.watcher.closeAll();

    modules = loadModules();
    win.webContents.send.mockClear();
    expect(modules.processEnv.getProcessEnvVars(UID).TOKEN).toBeUndefined();

    await mount(['.env', '.env.alice', '.env.bob']);
    await waitFor(() => env().TOKEN === 'bob-token', 'the saved overlay to be applied');
    expect(modules.ipc.getDotEnvOverlay(collectionPath)).toBe('.env.bob');
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ TOKEN: 'bob-token', USER: 'bob', BASE: 'https://api.test' });
  });

  it('drops the overlay when the collection is closed', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    modules.ipc.setDotEnvOverlay(win, collectionPath, '.env.alice');

    modules.watcher.removeCollectionWatcher(collectionPath, UID);

    expect(env().TOKEN).toBe(process.env.TOKEN);
    expect(() => modules.ipc.setDotEnvOverlay(win, collectionPath, '.env.bob')).toThrow('not open');
  });
});
