// electron-builder sets the package name, protocol and Linux desktop entry together.
const { name: APP_PROTOCOL } = require('../../package.json');

const WEB_CALLBACK_URL = 'https://oauth.usebruno.com/callback';
// The hosted page opens the official app. A fork needs its own direct redirect.
const SYSTEM_BROWSER_CALLBACK_URL = APP_PROTOCOL === 'bruno'
  ? WEB_CALLBACK_URL
  : `${APP_PROTOCOL}://app/oauth2/callback`;

const getOAuth2CallbackUrl = (callbackUrl, useSystemBrowser) =>
  callbackUrl || (useSystemBrowser ? SYSTEM_BROWSER_CALLBACK_URL : WEB_CALLBACK_URL);

module.exports = { APP_PROTOCOL, SYSTEM_BROWSER_CALLBACK_URL, getOAuth2CallbackUrl };
