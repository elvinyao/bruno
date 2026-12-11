/**
 * Fork feature: active .env file per collection (docs/fork/specs/active-dotenv.md).
 *
 * `bru run --dotenv .env.<name>` uses that file of the collection root instead of `.env`, the same
 * way the app does when the file is put in use in the collection header. The file replaces `.env`:
 * keys missing from it are not filled in from `.env`.
 */
const fs = require('fs');
const path = require('path');
const constants = require('../constants');

// Same file names the app accepts (isValidDotEnvFilename in bruno-electron/src/utils/filesystem.js).
const DOTENV_NAME = /^\.env(\.[a-zA-Z0-9._-]+)?$/;

const fail = (message, exitCode) => Object.assign(new Error(message), { exitCode });

/**
 * Path of the collection's `.env*` file in use: `.env` without `--dotenv` (which may not exist,
 * as upstream allows), otherwise the named file, which must exist in the collection root.
 * Throws an error carrying the CLI `exitCode` when the name or the file is not usable.
 */
const resolveDotEnvPath = (collectionPath, dotenv) => {
  if (dotenv === undefined || dotenv === null) {
    return path.join(collectionPath, '.env');
  }

  if (typeof dotenv !== 'string' || !DOTENV_NAME.test(dotenv)) {
    throw fail(`--dotenv expects a .env file name in the collection root, got: ${dotenv}`, constants.EXIT_STATUS.ERROR_INVALID_FILE);
  }

  const filePath = path.join(collectionPath, dotenv);
  if (!fs.existsSync(filePath)) {
    throw fail(`Dotenv file not found: ${dotenv}`, constants.EXIT_STATUS.ERROR_FILE_NOT_FOUND);
  }
  return filePath;
};

module.exports = { resolveDotEnvPath };
