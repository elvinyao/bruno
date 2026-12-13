const { handleOauth2ProtocolUrl } = require('./oauth2-protocol-handler');
const { APP_PROTOCOL } = require('./app-protocol');

// Store appProtocolUrl - will be handled in the `did-finish-load` event handler
const getAppProtocolUrlFromArgv = (argv) => {
  return argv.find((arg) => arg.startsWith(`${APP_PROTOCOL}://`));
};

// Handle app protocol URLs
const handleAppProtocolUrl = (url) => {
  if (isOauth2Url(url)) {
    handleOauth2ProtocolUrl(url);
  }
  return;
};

const isOauth2Url = (url) => {
  try {
    const urlObj = new URL(url);

    if (urlObj.protocol === `${APP_PROTOCOL}:` && urlObj.pathname === '/oauth2/callback') {
      return true;
    }
  } catch (error) {
    console.error('[Protocol Handler] Error handling protocol URL:', error);
  }
  return false;
};

module.exports = { handleAppProtocolUrl, getAppProtocolUrlFromArgv };
