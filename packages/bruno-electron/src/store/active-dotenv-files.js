/**
 * Fork feature: active .env file per collection (docs/fork/specs/active-dotenv.md).
 *
 * Remembers which `.env*` file of each collection is in use, across restarts. Kept on this machine
 * only (electron-store), never in the collection, so each person picks their own account.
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

  // The file picked for the collection, or null when none was picked (then `.env` is in use).
  get(collectionPath) {
    const all = this.store.get(KEY, {});
    return all[posixifyPath(collectionPath)] || null;
  }

  // Picking `.env` clears the entry, so the collection follows upstream behaviour again.
  set(collectionPath, filename) {
    const all = { ...this.store.get(KEY, {}) };
    const key = posixifyPath(collectionPath);
    if (filename && filename !== '.env') {
      all[key] = filename;
    } else {
      delete all[key];
    }
    this.store.set(KEY, all);
  }
}

module.exports = { ActiveDotEnvFiles };
