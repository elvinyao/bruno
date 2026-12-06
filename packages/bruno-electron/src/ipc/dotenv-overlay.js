/**
 * Fork feature: switchable .env overlay (docs/fork/specs/switchable-dotenv.md).
 */
const { ipcMain } = require('electron');
const { getActiveDotEnvFile, setActiveDotEnvFile } = require('../app/dotenv-overlay');

const assertCollectionPath = (collectionPath) => {
  if (!collectionPath || typeof collectionPath !== 'string') {
    throw new Error('A collection path is required');
  }
};

const getDotEnvOverlay = (collectionPath) => {
  assertCollectionPath(collectionPath);
  return getActiveDotEnvFile(collectionPath);
};

const setDotEnvOverlay = (win, collectionPath, filename) => {
  assertCollectionPath(collectionPath);
  if (filename !== null && typeof filename !== 'string') {
    throw new Error('The file name must be a string or null');
  }
  setActiveDotEnvFile(win, collectionPath, filename);
};

const registerDotEnvOverlayIpc = (mainWindow) => {
  ipcMain.handle('renderer:dotenv-overlay:get', (event, collectionPath) => getDotEnvOverlay(collectionPath));
  ipcMain.handle('renderer:dotenv-overlay:set', (event, collectionPath, filename) =>
    setDotEnvOverlay(mainWindow, collectionPath, filename)
  );
};

module.exports = {
  registerDotEnvOverlayIpc,
  getDotEnvOverlay,
  setDotEnvOverlay
};
