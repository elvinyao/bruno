/**
 * Fork feature: switchable .env overlay (docs/fork/specs/switchable-dotenv.md).
 *
 * Remembers which `.env.<name>` file is layered over `.env` for each collection, across restarts.
 * Keyed by the posix form of the collection path. The whole map is stored under one key because
 * electron-store treats dots in a key as nested paths and collection paths often contain dots.
 */
const Store = require('electron-store');
const { posixifyPath } = require('../utils/filesystem');

const KEY = 'activeDotEnvFiles';

class ActiveDotEnvFiles {
  constructor() {
    this.store = new Store({
      name: 'active-dotenv-files',
      clearInvalidConfig: true
    });
  }

  get(collectionPath) {
    const all = this.store.get(KEY, {});
    return all[posixifyPath(collectionPath)] || null;
  }

  set(collectionPath, filename) {
    const all = { ...this.store.get(KEY, {}) };
    const key = posixifyPath(collectionPath);
    if (filename) {
      all[key] = filename;
    } else {
      delete all[key];
    }
    this.store.set(KEY, all);
  }
}

module.exports = { ActiveDotEnvFiles };
