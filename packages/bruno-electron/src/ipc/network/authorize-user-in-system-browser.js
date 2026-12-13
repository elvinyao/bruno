const { app, shell } = require('electron');
const { APP_PROTOCOL } = require('../../utils/app-protocol');
const { registerOauth2AuthorizationRequest, rejectOauth2AuthorizationRequest } = require('../../utils/oauth2-protocol-handler');

const authorizeUserInSystemBrowser = ({ authorizeUrl, callbackUrl, grantType = 'authorization_code', expectedState = null }) => {
  return new Promise((resolve, reject) => {
    // xdg-mime can succeed even when a standalone AppImage has no desktop entry.
    const needsDesktopEntry = process.platform === 'linux' && APP_PROTOCOL !== 'bruno' && callbackUrl.startsWith(`${APP_PROTOCOL}://`);
    if (needsDesktopEntry && !app.getApplicationNameForProtocol(callbackUrl)) {
      reject(new Error(`Linux has no handler for ${APP_PROTOCOL}://. Install the .deb or .rpm package, integrate the AppImage with your desktop, or turn off “Use System Browser for OAuth2 Authorization” in Preferences → General.`));
      return;
    }

    // Replace callback URL in authorization URL
    const authorizationUrlObj = new URL(authorizeUrl);
    authorizationUrlObj.searchParams.set('redirect_uri', callbackUrl);
    const modifiedAuthorizeUrl = authorizationUrlObj.toString();

    // Set timeout for the request (5 minutes)
    const timeout = setTimeout(() => {
      rejectOauth2AuthorizationRequest(new Error('Authorization timeout'));
    }, 5 * 60 * 1000);

    // Wrap resolve/reject to clear timeout and add debugInfo
    const debugInfo = {
      data: []
    };

    const authorizationRequest = {
      request: {
        url: modifiedAuthorizeUrl,
        method: 'GET',
        headers: {},
        error: null
      },
      response: {
        headers: {},
        status: null,
        statusText: null,
        error: null
      },
      fromCache: false,
      completed: false
    };

    debugInfo.data.push(authorizationRequest);

    const wrappedResolve = (value) => {
      clearTimeout(timeout);
      if (grantType === 'implicit') {
        resolve({ implicitTokens: value, debugInfo });
      } else {
        resolve({ authorizationCode: value, debugInfo });
      }
    };

    const wrappedReject = (error) => {
      clearTimeout(timeout);
      reject(error);
    };

    registerOauth2AuthorizationRequest(wrappedResolve, wrappedReject, debugInfo, expectedState);

    // Open system browser
    shell.openExternal(modifiedAuthorizeUrl).catch((error) => {
      rejectOauth2AuthorizationRequest(error);
    });
  });
};

module.exports = { authorizeUserInSystemBrowser };
