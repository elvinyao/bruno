const { describe, it, expect, beforeAll, afterAll, beforeEach, afterEach } = require('@jest/globals');
const fs = require('fs');
const os = require('os');
const path = require('path');
const http = require('http');
const { runCli, runCollection } = require('./helpers/run-cli');

// Covers `bru run --dotenv .env.<name>`: the picked file is layered over the collection's .env
// (docs/fork/specs/switchable-dotenv.md).
describe('CLI run — --dotenv overlay', () => {
  let server;
  let baseUrl;
  let collectionDir;
  let received;

  beforeAll(async () => {
    server = http.createServer((req, res) => {
      received.push({ token: req.headers['x-token'], region: req.headers['x-region'] });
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
    collectionDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'bru-cli-dotenv-overlay-')));
    const write = (name, content) => fs.writeFileSync(path.join(collectionDir, name), content);
    write('bruno.json', JSON.stringify({ version: '1', name: 'dotenv-overlay', type: 'collection' }, null, 2) + '\n');
    write('collection.bru', 'meta {\n  name: dotenv-overlay\n  seq: 1\n}\n');
    write('echo.bru', `meta {
  name: echo
  type: http
  seq: 1
}

get {
  url: ${baseUrl}/echo
  body: none
  auth: none
}

headers {
  x-token: {{process.env.TOKEN}}
  x-region: {{process.env.REGION}}
}
`);
    write('.env', 'TOKEN=shared-token\nREGION=eu\n');
    write('.env.alice', 'TOKEN=alice-token\n');
  });

  afterEach(() => {
    fs.rmSync(collectionDir, { recursive: true, force: true, maxRetries: 3, retryDelay: 50 });
  });

  it('uses only .env without the flag', async () => {
    await runCollection(collectionDir, ['run', 'echo.bru']);
    expect(received).toEqual([{ token: 'shared-token', region: 'eu' }]);
  });

  it('layers the picked file over .env', async () => {
    await runCollection(collectionDir, ['run', 'echo.bru', '--dotenv', '.env.alice']);
    expect(received).toEqual([{ token: 'alice-token', region: 'eu' }]);
  });

  it('exits non-zero and sends nothing when the file is missing', async () => {
    const result = await runCli(['run', 'echo.bru', '--dotenv', '.env.carol', '--noproxy'], collectionDir);
    expect(result.code).toBe(5);
    expect(result.stderr + result.stdout).toContain('Dotenv file not found: .env.carol');
    expect(received).toEqual([]);
  });

  it('refuses a name that is not a .env.<name> file of the collection root', async () => {
    fs.writeFileSync(path.join(path.dirname(collectionDir), '.env.outside'), 'TOKEN=outside\n');
    const result = await runCli(['run', 'echo.bru', '--dotenv', '../.env.outside', '--noproxy'], collectionDir);
    fs.rmSync(path.join(path.dirname(collectionDir), '.env.outside'), { force: true });
    expect(result.code).toBe(10);
    expect(received).toEqual([]);
  });
});
