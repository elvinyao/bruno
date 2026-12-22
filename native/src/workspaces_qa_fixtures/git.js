const Module = require('module');
const fs = require('fs'); const path = require('path'); const os = require('os');
const orig = Module._load;
Module._load = function (req, parent, isMain) {
  if (req === 'js-yaml') return { load: (t) => JSON.parse(t) };
  if (req === './filesystem') return { writeFile: async (p, c) => fs.writeFileSync(p, c), validateName: () => true, isValidCollectionDirectory: () => false };
  if (req === './common') return { generateUidBasedOnHash: () => 'x' };
  if (req === './workspace-lock') return { withLock: async (k, f) => f(), getWorkspaceLockKey: () => 'k' };
  return orig.apply(this, arguments);
};
const m = require(process.argv[2]);
const scen = JSON.parse(fs.readFileSync(process.argv[3], 'utf8'));
(async () => {
  const out = [];
  for (const s of scen) {
    const ws = fs.mkdtempSync(path.join(os.tmpdir(), 'qaws-'));
    fs.writeFileSync(path.join(ws, 'workspace.yml'), JSON.stringify(s.config));
    if (s.gitignore !== null) fs.writeFileSync(path.join(ws, '.gitignore'), s.gitignore);
    const col = path.resolve(ws, s.collection);
    const r = {};
    try { await m.setCollectionGitRemote(ws, col, s.url); r.setErr = null; } catch (e) { r.setErr = e.message; }
    r.ymlAfterSet = fs.readFileSync(path.join(ws, 'workspace.yml'), 'utf8');
    r.giAfterSet = fs.existsSync(path.join(ws, '.gitignore')) ? fs.readFileSync(path.join(ws, '.gitignore'), 'utf8') : null;
    fs.writeFileSync(path.join(ws, 'workspace.yml'), JSON.stringify(s.config));
    try { await m.clearCollectionGitRemote(ws, col); r.clearErr = null; } catch (e) { r.clearErr = e.message; }
    r.giAfterClear = fs.existsSync(path.join(ws, '.gitignore')) ? fs.readFileSync(path.join(ws, '.gitignore'), 'utf8') : null;
    r.ymlAfterClear = fs.readFileSync(path.join(ws, 'workspace.yml'), 'utf8');
    out.push(r);
    fs.rmSync(ws, { recursive: true });
  }
  const rel = JSON.parse(fs.readFileSync(process.argv[4], 'utf8'));
  const relOut = rel.map(([a, b]) => m.makeRelativePath(a, b));
  console.log(JSON.stringify({ git: out, rel: relOut }));
})();
