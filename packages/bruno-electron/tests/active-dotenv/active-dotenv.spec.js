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
      active: require('../../src/app/active-dotenv'),
      ipc: require('../../src/ipc/active-dotenv'),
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

describe('active .env file per collection', () => {
  let collectionPath;
  let win;
  let modules;

  const write = (filename, content) => fs.writeFileSync(path.join(collectionPath, filename), content);
  const env = () => modules.processEnv.getProcessEnvVars(UID);
  const sent = (channel) =>
    win.webContents.send.mock.calls.filter(([c]) => c === channel).map(([, payload]) => payload);
  const fileUpdates = () => sent('main:dotenv-file-update');
  const processEnvUpdates = () => sent('main:process-env-update');
  const lastProcessEnvUpdate = () => processEnvUpdates()[processEnvUpdates().length - 1];
  const lastActiveUpdate = () => sent('main:active-dotenv-update').slice(-1)[0];
  const seen = (filename, exists = true) => fileUpdates().some((p) => p.filename === filename && p.exists === exists);
  const get = () => modules.ipc.getActiveDotEnv(UID, collectionPath);
  const set = (filename) => modules.ipc.setActiveDotEnv(win, UID, filename);

  const mount = async (filenames) => {
    modules.watcher.addCollectionWatcher(win, collectionPath, UID);
    await waitFor(() => filenames.every((f) => seen(f)), `watcher to report ${filenames.join(', ')}`);
  };

  beforeEach(() => {
    for (const key of Object.keys(mockStoreData)) delete mockStoreData[key];
    collectionPath = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'bruno-active.dotenv-')));
    win = { isDestroyed: () => false, webContents: { send: jest.fn() } };
    modules = loadModules();
    write('.env', 'API_USER=shared\nAPI_PASS=shared-pass\nBASE=https://api.test\n');
    write('.env.alice', 'API_USER=alice\nAPI_PASS=alice-pass\nBASE=https://api.test\n');
    write('.env.bob', 'API_USER=bob\nAPI_PASS=bob-pass\n');
  });

  afterEach(async () => {
    await modules.watcher.closeAll();
    fs.rmSync(collectionPath, { recursive: true, force: true, maxRetries: 3, retryDelay: 50 });
  });

  it('uses .env as upstream does until another file is picked', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);

    expect(env()).toMatchObject({ API_USER: 'shared', API_PASS: 'shared-pass', BASE: 'https://api.test' });
    expect(processEnvUpdates()).toEqual([]);
    expect(get()).toBe('.env');
  });

  it('replaces .env with the picked file and tells the renderer', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);

    expect(set('.env.alice')).toBe('.env.alice');
    expect(env()).toMatchObject({ API_USER: 'alice', API_PASS: 'alice-pass' });
    expect(lastProcessEnvUpdate()).toEqual({
      collectionUid: UID,
      processEnvVariables: { API_USER: 'alice', API_PASS: 'alice-pass', BASE: 'https://api.test' }
    });
    expect(lastActiveUpdate()).toEqual({ collectionUid: UID, filename: '.env.alice' });

    // .env.bob has no BASE: it must not be filled in from .env
    set('.env.bob');
    expect(env()).toMatchObject({ API_USER: 'bob', API_PASS: 'bob-pass' });
    expect(env().BASE).toBe(process.env.BASE);
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ API_USER: 'bob', API_PASS: 'bob-pass' });

    set('.env');
    expect(env()).toMatchObject({ API_USER: 'shared', BASE: 'https://api.test' });
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({
      API_USER: 'shared',
      API_PASS: 'shared-pass',
      BASE: 'https://api.test'
    });
    expect(lastActiveUpdate()).toEqual({ collectionUid: UID, filename: '.env' });
    expect(get()).toBe('.env');
  });

  it('follows edits to the file in use and keeps it in use when .env changes', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    set('.env.alice');

    write('.env.alice', 'API_USER=alice\nAPI_PASS=alice-rotated\n');
    await waitFor(() => env().API_PASS === 'alice-rotated', 'the edited file in use');
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ API_USER: 'alice', API_PASS: 'alice-rotated' });

    const before = processEnvUpdates().length;
    write('.env', 'API_USER=shared\nAPI_PASS=changed\n');
    await waitFor(() => seen('.env') && processEnvUpdates().length > before, 'the re-sent values after the .env edit');
    expect(env().API_PASS).toBe('alice-rotated');
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ API_USER: 'alice', API_PASS: 'alice-rotated' });
  });

  it('sends no account at all when the file in use is deleted, and resumes when it returns', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    set('.env.alice');

    fs.unlinkSync(path.join(collectionPath, '.env.alice'));
    await waitFor(() => env().API_USER === process.env.API_USER, 'the deleted file to drop out');
    expect(env().API_PASS).toBe(process.env.API_PASS);
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({});
    expect(get()).toBe('.env.alice');

    write('.env.alice', 'API_USER=alice-again\n');
    await waitFor(() => env().API_USER === 'alice-again', 'the file to come back');
  });

  it('rejects names that are not a .env file of an open collection', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    const setFor = (uid, filename) => () => modules.ipc.setActiveDotEnv(win, uid, filename);

    expect(setFor(UID, '.env.carol')).toThrow('not in the collection root');
    expect(setFor(UID, '../.env.alice')).toThrow('not a .env file name');
    expect(setFor(UID, 'secrets.txt')).toThrow('not a .env file name');
    expect(setFor(UID, 42)).toThrow('must be a string');
    expect(setFor('other-uid', '.env.alice')).toThrow('not open');
    expect(setFor(undefined, '.env.alice')).toThrow('collection uid is required');

    expect(env().API_USER).toBe('shared');
    expect(get()).toBe('.env');
  });

  it('restores the choice after a restart, also when asked before the watcher reports', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    set('.env.bob');
    await modules.watcher.closeAll();

    modules = loadModules();
    win.webContents.send.mockClear();
    expect(get()).toBe('.env.bob');
    expect(modules.processEnv.getProcessEnvVars(UID).API_USER).toBe(process.env.API_USER);

    await mount(['.env', '.env.alice', '.env.bob']);
    await waitFor(() => env().API_USER === 'bob', 'the saved choice to be applied');
    expect(get()).toBe('.env.bob');
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({ API_USER: 'bob', API_PASS: 'bob-pass' });
  });

  it('reopens with empty collection variables if both selected and default files disappeared', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    set('.env.alice');
    modules.watcher.removeCollectionWatcher(collectionPath, UID);
    fs.unlinkSync(path.join(collectionPath, '.env.alice'));
    fs.unlinkSync(path.join(collectionPath, '.env'));
    win.webContents.send.mockClear();
    await mount(['.env.bob']);
    expect(get()).toBe('.env.alice');
    expect(lastProcessEnvUpdate().processEnvVariables).toEqual({});
    expect(env().API_USER).toBe(process.env.API_USER);
    set('.env');
    expect(env().API_USER).toBe(process.env.API_USER);
  });

  it('forgets the file in use for the session when the collection is closed', async () => {
    await mount(['.env', '.env.alice', '.env.bob']);
    set('.env.alice');

    modules.watcher.removeCollectionWatcher(collectionPath, UID);

    expect(env().API_USER).toBe(process.env.API_USER);
    expect(() => set('.env.bob')).toThrow('not open');
  });
});
