jest.mock('../../package.json', () => ({ name: 'bruno-fork' }));
jest.mock('electron', () => ({
  app: { getApplicationNameForProtocol: jest.fn() },
  shell: { openExternal: jest.fn() }
}));
jest.mock('../../src/utils/oauth2-protocol-handler', () => ({
  registerOauth2AuthorizationRequest: jest.fn()
}));

const { app, shell } = require('electron');
const { registerOauth2AuthorizationRequest } = require('../../src/utils/oauth2-protocol-handler');
const { authorizeUserInSystemBrowser } = require('../../src/ipc/network/authorize-user-in-system-browser');

const platform = process.platform;
const authorizeUrl = 'https://example.org/authorize';
const callbackUrl = 'bruno-fork://app/oauth2/callback';

beforeEach(() => {
  Object.defineProperty(process, 'platform', { value: 'linux' });
  shell.openExternal.mockResolvedValue();
});

afterEach(() => {
  Object.defineProperty(process, 'platform', { value: platform });
  jest.resetAllMocks();
});

test('an unintegrated AppImage reports the missing handler before opening a browser or waiting for OAuth', async () => {
  app.getApplicationNameForProtocol.mockReturnValue('');
  await expect(authorizeUserInSystemBrowser({ authorizeUrl, callbackUrl })).rejects.toThrow('Linux has no handler for bruno-fork://');
  expect(registerOauth2AuthorizationRequest).not.toHaveBeenCalled();
  expect(shell.openExternal).not.toHaveBeenCalled();
});

test.each([
  ['linux', callbackUrl, true],
  ['linux', 'https://example.org/callback', false],
  ['darwin', callbackUrl, false],
  ['win32', callbackUrl, false]
])('opens the configured callback on %s for %s', async (os, redirect, checkHandler) => {
  Object.defineProperty(process, 'platform', { value: os });
  app.getApplicationNameForProtocol.mockReturnValue('Bruno Fork');
  registerOauth2AuthorizationRequest.mockImplementation((resolve) => resolve('code'));
  const result = await authorizeUserInSystemBrowser({ authorizeUrl, callbackUrl: redirect });
  expect(result.authorizationCode).toBe('code');
  expect(app.getApplicationNameForProtocol).toHaveBeenCalledTimes(checkHandler ? 1 : 0);
  expect(new URL(shell.openExternal.mock.calls[0][0]).searchParams.get('redirect_uri')).toBe(redirect);
});
