const { describe, it, expect, beforeAll, afterAll, beforeEach, afterEach } = require('@jest/globals');
const fs = require('fs');
const os = require('os');
const path = require('path');
const http = require('http');
const { runCli, runCollection } = require('./helpers/run-cli');

// Covers `bru run --dotenv .env.<name>`: the named file is used instead of the collection's .env,
// here for collection-level Basic Auth that requests inherit (docs/fork/specs/active-dotenv.md).
describe('CLI run — --dotenv picks the .env file in use', () => {
  let server;
  let baseUrl;
  let collectionDir;
  let received;

  const basic = (user, pass) => `Basic ${Buffer.from(`${user}:${pass}`).toString('base64')}`;

  beforeAll(async () => {
    server = http.createServer((req, res) => {
      received.push({ authorization: req.headers.authorization, region: req.headers['x-region'] });
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end('{"ok":true}');
    });
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    baseUrl = `http://127.0.0.1:${server.address().port}`;
  });

  afterAll(async () => {
    await new Promise((resolve) => server.close(resolve));
  });

  beforeEach(() => {
    received = [];
    collectionDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'bru-cli-active-dotenv-')));
    const write = (name, content) => fs.writeFileSync(path.join(collectionDir, name), content);
    write('bruno.json', JSON.stringify({ version: '1', name: 'active-dotenv', type: 'collection' }, null, 2) + '\n');
    write('collection.bru', `auth {
  mode: basic
}

auth:basic {
  username: {{process.env.API_USER}}
  password: {{process.env.API_PASS}}
}
`);
    write('echo.bru', `meta {
  name: echo
  type: http
  seq: 1
}

get {
  url: ${baseUrl}/echo
  body: none
  auth: inherit
}

headers {
  x-region: {{process.env.REGION}}
}
`);
    write('.env', 'API_USER=shared\nAPI_PASS=shared-pass\nREGION=eu\n');
    write('.env.alice', 'API_USER=alice\nAPI_PASS=alice-pass\n');
  });

  afterEach(() => {
    fs.rmSync(collectionDir, { recursive: true, force: true, maxRetries: 3, retryDelay: 50 });
  });

  it('uses .env without the flag', async () => {
    await runCollection(collectionDir, ['run', 'echo.bru']);
    expect(received).toEqual([{ authorization: basic('shared', 'shared-pass'), region: 'eu' }]);
  });

  it('uses the named file instead of .env, without filling in its missing keys from .env', async () => {
    await runCollection(collectionDir, ['run', 'echo.bru', '--dotenv', '.env.alice']);
    expect(received).toHaveLength(1);
    expect(received[0].authorization).toBe(basic('alice', 'alice-pass'));
    expect(received[0].region).not.toBe('eu');
  });

  it('accepts .env itself', async () => {
    await runCollection(collectionDir, ['run', 'echo.bru', '--dotenv', '.env']);
    expect(received).toEqual([{ authorization: basic('shared', 'shared-pass'), region: 'eu' }]);
  });

  it('exits non-zero and sends nothing when the file is missing', async () => {
    const result = await runCli(['run', 'echo.bru', '--dotenv', '.env.carol', '--noproxy'], collectionDir);
    expect(result.code).toBe(5);
    expect(result.stderr + result.stdout).toContain('Dotenv file not found: .env.carol');
    expect(received).toEqual([]);
  });

  it('refuses a name that is not a .env file of the collection root', async () => {
    const outside = path.join(path.dirname(collectionDir), '.env.outside');
    fs.writeFileSync(outside, 'API_USER=outside\n');
    const result = await runCli(['run', 'echo.bru', '--dotenv', '../.env.outside', '--noproxy'], collectionDir);
    fs.rmSync(outside, { force: true });
    expect(result.code).toBe(10);
    expect(received).toEqual([]);
  });
});
