/**
 * Fork feature: active .env file per collection (docs/fork/specs/active-dotenv.md).
 */
const { ipcMain } = require('electron');
const { getActiveDotEnvFile, setActiveDotEnvFile } = require('../app/active-dotenv');

const assertCollectionUid = (collectionUid) => {
  if (!collectionUid || typeof collectionUid !== 'string') {
    throw new Error('A collection uid is required');
  }
};

const getActiveDotEnv = (collectionUid, collectionPath) => {
  assertCollectionUid(collectionUid);
  return getActiveDotEnvFile(collectionUid, typeof collectionPath === 'string' ? collectionPath : null);
};

const setActiveDotEnv = (win, collectionUid, filename) => {
  assertCollectionUid(collectionUid);
  if (typeof filename !== 'string') {
    throw new Error('The file name must be a string');
  }
  return setActiveDotEnvFile(win, collectionUid, filename);
};

const registerActiveDotEnvIpc = (mainWindow) => {
  ipcMain.handle('renderer:active-dotenv:get', (event, collectionUid, collectionPath) =>
    getActiveDotEnv(collectionUid, collectionPath)
  );
  ipcMain.handle('renderer:active-dotenv:set', (event, collectionUid, filename) =>
    setActiveDotEnv(mainWindow, collectionUid, filename)
  );
};

module.exports = {
  registerActiveDotEnvIpc,
  getActiveDotEnv,
  setActiveDotEnv
};
