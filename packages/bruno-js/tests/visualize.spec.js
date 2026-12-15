const { describe, it, expect, beforeAll } = require('@jest/globals');
const ScriptRuntime = require('../src/runtime/script-runtime');
const { loader: quickJsLoader } = require('../src/sandbox/quickjs');

const runResponseScript = (runtime, script) => {
  const request = { method: 'GET', url: 'http://localhost:3000/users', headers: {} };
  const response = { status: 200, statusText: 'OK', headers: {}, data: [{ id: 1 }] };
  return new ScriptRuntime({ runtime }).runResponseScript(script, request, response, {}, {}, '.', () => {}, {});
};

describe.each(['nodevm', 'quickjs'])('bru.visualize() in a post-response script on %s', (runtime) => {
  beforeAll(async () => {
    if (runtime === 'quickjs') {
      await quickJsLoader();
    }
  });

  it('ignores the call and lets the rest of the script run', async () => {
    const result = await runResponseScript(
      runtime,
      `
        bru.visualize('<h1>Users</h1>');
        bru.visualize('table', { name: 'users', provider: 'ag-grid', props: { rowData: res.getBody() } });
        bru.setVar('afterVisualize', 'ran');
      `
    );

    expect(result.runtimeVariables.afterVisualize).toBe('ran');
  });
});
