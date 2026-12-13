/**
 * Fork feature: active .env file per collection (docs/fork/specs/active-dotenv.md).
 *
 * A collection may hold several `.env*` files in its root (`.env`, `.env.alice`, `.env.bob`, ...),
 * usually with the same keys and different values. Exactly one of them is in use. Its variables
 * replace, not extend, the collection's `.env` for every request the collection sends, so a key
 * missing from the file in use is never filled in from another file. With `.env` in use (the
 * default) behaviour is upstream's.
 *
 * The dotenv watcher reports every `.env*` file of a collection here, so this module always knows
 * the current content of each file without reading the disk itself. When a collection is mounted,
 * chokidar reports every existing file once, which also restores a saved choice.
 */
const { ActiveDotEnvFiles } = require('../store/active-dotenv-files');
const { clearDotEnvVars, setActiveDotEnvVars } = require('../store/process-env');
const { isValidDotEnvFilename } = require('../utils/filesystem');

const DEFAULT_FILE = '.env';

const store = new ActiveDotEnvFiles();

// collectionUid -> { collectionPath, files: Map<filename, vars> }, `.env` included
const collections = new Map();

const activeFileOf = (state) => store.get(state.collectionPath) || DEFAULT_FILE;

const sendProcessEnv = (win, collectionUid, active, processEnvVariables) => {
  if (!win || win.isDestroyed()) {
    return;
  }
  win.webContents.send('main:process-env-update', { collectionUid, processEnvVariables });
  win.webContents.send('main:active-dotenv-update', { collectionUid, filename: active });
};

/**
 * Hand the variables of the file in use to the process-env store and send them to the renderer,
 * so the variables view, highlighting and code generation show the values requests will use.
 * A missing file gives no collection variables at all rather than another file's values.
 */
const apply = (win, collectionUid) => {
  const state = collections.get(collectionUid);
  const active = activeFileOf(state);
  const vars = state.files.get(active) || {};

  // `.env` in use: leave the upstream store entry alone, exactly as upstream does.
  setActiveDotEnvVars(collectionUid, active === DEFAULT_FILE ? null : vars);
  sendProcessEnv(win, collectionUid, active, { ...vars });
};

const resetCollection = (collectionUid, collectionPath, win) => {
  // A missing file emits no initial watcher event. Never reuse values from a previous mount.
  clearDotEnvVars(collectionUid);
  collections.set(collectionUid, { collectionPath, files: new Map() });
  if (activeFileOf(collections.get(collectionUid)) === DEFAULT_FILE) {
    setActiveDotEnvVars(collectionUid, null);
  } else {
    apply(win, collectionUid);
  }
};

const forgetCollection = (collectionUid) => {
  collections.delete(collectionUid);
  setActiveDotEnvVars(collectionUid, null);
};

/**
 * Called by the dotenv watcher after it has sent its own `main:dotenv-file-update` for a collection
 * file. The upstream renderer copies `.env` into the collection's process env on that update, so
 * when another file is in use this re-sends that file's variables afterwards and they win.
 * `vars` is null when the file was deleted.
 */
const onCollectionDotEnvFile = (win, collectionUid, collectionPath, filename, vars) => {
  if (!collections.has(collectionUid)) {
    return;
  }
  const state = collections.get(collectionUid);
  if (vars) {
    state.files.set(filename, vars);
  } else {
    state.files.delete(filename);
  }

  const active = activeFileOf(state);
  if (active !== DEFAULT_FILE && (filename === DEFAULT_FILE || filename === active)) {
    apply(win, collectionUid);
  }
};

const requireCollection = (collectionUid) => {
  const state = collections.get(collectionUid);
  if (!state) {
    throw new Error('The collection is not open');
  }
  return state;
};

/**
 * The file in use for a collection; `.env` unless another one was picked. The renderer may ask
 * before the watcher has reported the collection, so the saved choice is read by path then.
 */
const getActiveDotEnvFile = (collectionUid, collectionPath) => {
  const state = collections.get(collectionUid);
  if (state) {
    return activeFileOf(state);
  }
  return (collectionPath && store.get(collectionPath)) || DEFAULT_FILE;
};

/**
 * Put `filename` in use for an open collection. It must be a `.env*` file the watcher has reported
 * for that collection, which also confines it to the collection root. `.env` is always accepted,
 * even when it does not exist, because it is the default.
 */
const setActiveDotEnvFile = (win, collectionUid, filename) => {
  const state = requireCollection(collectionUid);
  if (!isValidDotEnvFilename(filename)) {
    throw new Error(`${filename} is not a .env file name`);
  }
  if (filename !== DEFAULT_FILE && !state.files.has(filename)) {
    throw new Error(`${filename} is not in the collection root`);
  }

  store.set(state.collectionPath, filename);
  apply(win, collectionUid);
  return filename;
};

module.exports = {
  DEFAULT_FILE,
  resetCollection,
  forgetCollection,
  onCollectionDotEnvFile,
  getActiveDotEnvFile,
  setActiveDotEnvFile
};
