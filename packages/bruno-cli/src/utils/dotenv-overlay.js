/**
 * Fork feature: switchable .env overlay (docs/fork/specs/switchable-dotenv.md).
 *
 * `bru run --dotenv .env.<name>` layers that file of the collection root over `.env`, the same
 * way the app does when the file is picked in the collection header.
 */
const fs = require('fs');
const path = require('path');
const { parseDotEnv } = require('@usebruno/filestore');
const constants = require('../constants');

// Same file names the app accepts (isValidDotEnvFilename in bruno-electron/src/utils/filesystem.js).
const OVERLAY_NAME = /^\.env\.[a-zA-Z0-9._-]+$/;

const fail = (message, exitCode) => Object.assign(new Error(message), { exitCode });

/**
 * Variables of `filename` in the collection root.
 * Throws an error carrying the CLI `exitCode` when the name or the file is not usable.
 */
const readDotEnvOverlay = (collectionPath, filename) => {
  if (!OVERLAY_NAME.test(filename)) {
    throw fail(`--dotenv expects a .env.<name> file in the collection root, got: ${filename}`, constants.EXIT_STATUS.ERROR_INVALID_FILE);
  }

  const filePath = path.join(collectionPath, filename);
  if (!fs.existsSync(filePath)) {
    throw fail(`Dotenv file not found: ${filename}`, constants.EXIT_STATUS.ERROR_FILE_NOT_FOUND);
  }

  return parseDotEnv(fs.readFileSync(filePath, 'utf8'));
};

module.exports = { readDotEnvOverlay };
