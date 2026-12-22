const Module = require('module');
const orig = Module._load;
Module._load = function (req, parent, isMain) {
  if (req === 'js-yaml') return { load: () => ({}) };
  if (req === './filesystem') return { writeFile: async () => {}, validateName: () => true, isValidCollectionDirectory: () => false };
  if (req === './common') return { generateUidBasedOnHash: () => 'x' };
  if (req === './workspace-lock') return { withLock: async (k, f) => f(), getWorkspaceLockKey: () => 'k' };
  return orig.apply(this, arguments);
};
const m = require(process.argv[2]);
const cases = JSON.parse(require('fs').readFileSync(process.argv[3], 'utf8'));
const out = cases.map((c) => {
  const cfg = { ...c, info: { name: c.name, type: c.type } };
  return m.generateYamlContent(cfg);
});
console.log(JSON.stringify(out));
