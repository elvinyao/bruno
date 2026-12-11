import { useCallback, useEffect, useSyncExternalStore } from 'react';

/**
 * Fork feature: active .env file per collection (docs/fork/specs/active-dotenv.md).
 *
 * The `.env*` file in use for each collection lives in the main process. This keeps one renderer
 * copy, shared by the collection header switcher and the .env Files list, and kept current by the
 * main process's `main:active-dotenv-update` pushes.
 */
const DEFAULT_FILE = '.env';

const activeFiles = new Map(); // collectionUid -> filename
const listeners = new Set();
let subscribedToMain = false;

const notify = () => listeners.forEach((listener) => listener());

const store = (collectionUid, filename) => {
  if (activeFiles.get(collectionUid) !== filename) {
    activeFiles.set(collectionUid, filename);
    notify();
  }
};

const subscribe = (listener) => {
  if (!subscribedToMain && window.ipcRenderer) {
    subscribedToMain = true;
    window.ipcRenderer.on('main:active-dotenv-update', ({ collectionUid, filename }) => store(collectionUid, filename));
  }
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/**
 * The file in use for the collection (`.env` until the main process says otherwise) and a setter
 * that asks the main process to switch. The setter's promise rejects when the main process
 * refuses the file.
 */
const useActiveDotEnvFile = (collection) => {
  const collectionUid = collection.uid;
  const collectionPath = collection.pathname;

  const activeFile = useSyncExternalStore(subscribe, () => activeFiles.get(collectionUid) || DEFAULT_FILE);

  useEffect(() => {
    if (activeFiles.has(collectionUid)) {
      return;
    }
    window.ipcRenderer
      .invoke('renderer:active-dotenv:get', collectionUid, collectionPath)
      .then((filename) => {
        if (!activeFiles.has(collectionUid)) store(collectionUid, filename || DEFAULT_FILE);
      })
      .catch(() => {});
  }, [collectionUid, collectionPath]);

  const selectFile = useCallback(
    (filename) =>
      window.ipcRenderer
        .invoke('renderer:active-dotenv:set', collectionUid, filename)
        .then((applied) => store(collectionUid, applied || filename)),
    [collectionUid]
  );

  return [activeFile, selectFile];
};

/**
 * Where the file in use stands among the collection's `.env*` files: `ok`, `none` (the default
 * `.env` does not exist, which is upstream's no-.env state) or `missing` (a picked file is gone,
 * so requests carry no collection .env variables at all).
 */
export const getActiveDotEnvState = (activeFile, dotEnvFiles = []) => {
  if (dotEnvFiles.some((file) => file.filename === activeFile)) return 'ok';
  return activeFile === DEFAULT_FILE ? 'none' : 'missing';
};

// For tests: forget every collection's file in use.
export const resetActiveDotEnvFiles = () => {
  activeFiles.clear();
  notify();
};

export default useActiveDotEnvFile;
