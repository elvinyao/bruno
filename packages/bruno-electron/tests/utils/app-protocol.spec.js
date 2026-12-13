const fork = require('../../electron-builder-config.fork');

jest.mock('../../src/utils/oauth2-protocol-handler', () => ({ handleOauth2ProtocolUrl: jest.fn() }));

const loadBuild = (metadata) => {
  let build;
  jest.isolateModules(() => {
    jest.doMock('../../package.json', () => metadata);
    build = {
      ...require('../../src/utils/app-protocol'),
      ...require('../../src/utils/deeplink'),
      ...require('../../src/utils/oauth2-protocol-handler')
    };
  });
  return build;
};

test('the packaged fork handles its own protocol and system browser callbacks', () => {
  const build = loadBuild(fork.extraMetadata);
  const callback = 'bruno-fork://app/oauth2/callback';
  const upstream = 'bruno://app/oauth2/callback';
  expect(build.APP_PROTOCOL).toBe('bruno-fork');
  for (const platform of [fork.mac, fork.linux, fork.win]) {
    expect(platform.protocols[0].schemes).toEqual([build.APP_PROTOCOL]);
  }
  expect(fork.linux.desktop.entry.MimeType).toBe('x-scheme-handler/bruno-fork;');
  expect(build.getOAuth2CallbackUrl('', true)).toBe(callback);
  expect(build.getOAuth2CallbackUrl('', false)).toBe('https://oauth.usebruno.com/callback');
  expect(build.getOAuth2CallbackUrl('https://example.org/custom', true)).toBe('https://example.org/custom');
  expect(build.getAppProtocolUrlFromArgv(['app', upstream, callback])).toBe(callback);
  build.handleAppProtocolUrl(upstream);
  build.handleAppProtocolUrl(callback);
  expect(build.handleOauth2ProtocolUrl).toHaveBeenCalledTimes(1);
  expect(build.handleOauth2ProtocolUrl).toHaveBeenCalledWith(callback);
});

test('the standard build keeps its original protocol and default callback', () => {
  const build = loadBuild({ name: 'bruno' });
  expect(build.getAppProtocolUrlFromArgv(['bruno://app/oauth2/callback'])).toBe('bruno://app/oauth2/callback');
  expect(build.getOAuth2CallbackUrl('', true)).toBe('https://oauth.usebruno.com/callback');
});
