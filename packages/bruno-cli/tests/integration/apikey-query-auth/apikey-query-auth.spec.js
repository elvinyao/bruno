const { describe, it, expect, beforeAll, afterAll, beforeEach, afterEach } = require('@jest/globals');
const fs = require('fs');
const path = require('path');
const { startLocalServer } = require('../helpers/local-server');
const { createFixtureSeeder } = require('../helpers/tmp-dir');
const { runCollection } = require('../helpers/run-cli');
const { stripAnsi } = require('../helpers/strip-ansi');

// A CLI run spawns a fresh node process, which outruns jest's 5s default on a loaded CI box.
const RUN_TIMEOUT = 60000;

// Both requests start their URL with {{baseUrl}}, so the api key can only be added to the query
// string once the URL has been interpolated.
//
//   opencollection.yml  -> collection auth: apikey api_key={{apiKeyValue}}, placement query
//   inherit.yml         -> GET {{baseUrl}}/x, auth: inherit
//   request-level.yml   -> GET {{baseUrl}}/y?page=1, auth: apikey req_key={{apiKeyValue}}, placement query
describe('CLI run — api key auth in query params with a templated URL', () => {
  const fixtureDir = path.join(__dirname, 'fixtures', 'collection');

  const { seedFixture, removeSeededFixtures } = createFixtureSeeder();

  let server;
  let workDir;
  let requestedUrls;

  beforeAll(async () => {
    server = await startLocalServer((req, res) => {
      requestedUrls.push(req.url);
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ ok: true }));
    });
  });

  afterAll(async () => {
    await server.close();
  });

  beforeEach(() => {
    requestedUrls = [];
    workDir = seedFixture(fixtureDir, 'apikey-query-auth');

    // The server listens on an ephemeral port, so the environment is written per run.
    fs.mkdirSync(path.join(workDir, 'environments'), { recursive: true });
    fs.writeFileSync(
      path.join(workDir, 'environments', 'local.yml'),
      [
        'name: local',
        'variables:',
        '  - name: baseUrl',
        `    value: ${server.baseUrl}`,
        '  - name: apiKeyValue',
        '    value: secret-value',
        ''
      ].join('\n')
    );
  });

  afterEach(() => {
    removeSeededFixtures();
  });

  const run = async (requestFile) => {
    const { stdout, stderr } = await runCollection(workDir, ['run', requestFile, '--env', 'local']);
    return stripAnsi(`${stdout}${stderr}`);
  };

  it('adds the collection api key to a request that inherits auth', async () => {
    const output = await run('inherit.yml');

    expect(requestedUrls).toEqual(['/x?api_key=secret-value']);
    expect(output).not.toContain('Invalid URL');
  }, RUN_TIMEOUT);

  it('encodes the query key value exactly once with URL encoding enabled', async () => {
    fs.appendFileSync(path.join(workDir, 'request-level.yml'), '\nsettings:\n  encodeUrl: true\n');
    const envFile = path.join(workDir, 'environments', 'local.yml');
    fs.writeFileSync(envFile, fs.readFileSync(envFile, 'utf8').replace('secret-value', 'A+B/C='));
    await run('request-level.yml');
    expect(requestedUrls).toEqual(['/y?page=1&req_key=A%2BB%2FC%3D']);
  }, RUN_TIMEOUT);

  it('adds a request-level api key alongside the existing query params', async () => {
    const output = await run('request-level.yml');

    expect(requestedUrls).toEqual(['/y?page=1&req_key=secret-value']);
    expect(output).not.toContain('Invalid URL');
  }, RUN_TIMEOUT);
});
