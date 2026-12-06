/**
 * Fork feature: switchable .env overlay (docs/fork/specs/switchable-dotenv.md).
 *
 * A collection may hold `.env.<name>` files next to `.env`. The user picks at most one of them and
 * its variables are layered over `.env` (same key: the picked file wins) for every request the
 * collection sends. With nothing picked, behaviour is upstream's.
 *
 * The dotenv watcher reports every `.env*` file of a collection here, so this module always knows
 * the current content of each file without reading the disk itself. That also restores a saved
 * choice on its own: when a collection is mounted, chokidar reports every existing file once.
 */
const path = require('path');
const { ActiveDotEnvFiles } = require('../store/active-dotenv-files');
const { setDotEnvOverlayVars } = require('../store/process-env');
const { isValidDotEnvFilename } = require('../utils/filesystem');

const activeFiles = new ActiveDotEnvFiles();

// collectionUid -> { collectionPath, files: Map<filename, vars> }, `.env` included
const collections = new Map();

// Windows paths are case-insensitive; elsewhere the watcher and the renderer use the same spelling.
const samePath = (a, b) => {
  const [left, right] = [path.resolve(a), path.resolve(b)];
  return process.platform === 'win32' ? left.toLowerCase() === right.toLowerCase() : left === right;
};

const findCollectionUid = (collectionPath) => {
  for (const [uid, state] of collections) {
    if (samePath(state.collectionPath, collectionPath)) {
      return uid;
    }
  }
  return null;
};

const sendProcessEnv = (win, collectionUid, state, overlay) => {
  if (!win || win.isDestroyed()) {
    return;
  }
  win.webContents.send('main:process-env-update', {
    collectionUid,
    processEnvVariables: { ...state.files.get('.env'), ...overlay }
  });
};

/**
 * Recompute the overlay of one collection, hand it to the process-env store and send the renderer
 * the merged collection variables, so the variables view and code generation show the values
 * requests will use.
 */
const applyOverlay = (win, collectionUid) => {
  const state = collections.get(collectionUid);
  const active = activeFiles.get(state.collectionPath);
  const overlay = (active && state.files.get(active)) || {};

  setDotEnvOverlayVars(collectionUid, overlay);
  sendProcessEnv(win, collectionUid, state, overlay);
};

const resetCollection = (collectionUid, collectionPath) => {
  collections.set(collectionUid, { collectionPath, files: new Map() });
  setDotEnvOverlayVars(collectionUid, null);
};

const forgetCollection = (collectionUid) => {
  collections.delete(collectionUid);
  setDotEnvOverlayVars(collectionUid, null);
};

/**
 * Called by the dotenv watcher after it has sent its own `main:dotenv-file-update` for a collection
 * file, so a `main:process-env-update` sent from here reaches the renderer after the upstream
 * payload and wins. `vars` is null when the file was deleted.
 */
const onCollectionDotEnvFile = (win, collectionUid, collectionPath, filename, vars) => {
  if (!collections.has(collectionUid)) {
    resetCollection(collectionUid, collectionPath);
  }
  const state = collections.get(collectionUid);
  if (vars) {
    state.files.set(filename, vars);
  } else {
    state.files.delete(filename);
  }

  const active = activeFiles.get(state.collectionPath);
  if (active && (filename === '.env' || filename === active)) {
    applyOverlay(win, collectionUid);
  }
};

// The choice is stored under the watcher's spelling of the collection path.
const getActiveDotEnvFile = (collectionPath) => {
  const collectionUid = findCollectionUid(collectionPath);
  return activeFiles.get(collectionUid ? collections.get(collectionUid).collectionPath : collectionPath);
};

/**
 * Pick `.env.<name>` for an open collection, or clear the choice with `null`. The file must be one
 * the watcher has reported for that collection, which also confines it to the collection root.
 */
const setActiveDotEnvFile = (win, collectionPath, filename) => {
  const collectionUid = findCollectionUid(collectionPath);
  if (!collectionUid) {
    throw new Error('The collection is not open');
  }

  if (filename !== null) {
    const isOverlayName = isValidDotEnvFilename(filename) && filename !== '.env';
    if (!isOverlayName || !collections.get(collectionUid).files.has(filename)) {
      throw new Error(`${filename} is not a .env.<name> file in the collection root`);
    }
  }

  activeFiles.set(collections.get(collectionUid).collectionPath, filename);
  applyOverlay(win, collectionUid);
};

module.exports = {
  resetCollection,
  forgetCollection,
  onCollectionDotEnvFile,
  getActiveDotEnvFile,
  setActiveDotEnvFile
};
