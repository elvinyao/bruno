// Builds the fork's installers for the platform this runs on: node scripts/fork/build-desktop.js [x64|arm64]
// Run `npm run build:web` first. Unlike scripts/build-electron.js, any failure exits non-zero, so CI stops.
const fs = require('fs-extra');
const path = require('path');
const { execFileSync } = require('child_process');

const root = path.resolve(__dirname, '../..');
const electronDir = path.join(root, 'packages/bruno-electron');
const webDir = path.join(electronDir, 'web');
const appDist = path.join(root, 'packages/bruno-app/dist');

const OS_FLAGS = { darwin: '--mac', win32: '--win', linux: '--linux' };
const ARCHES = ['x64', 'arm64'];

const rewriteFiles = (dir, extension, rewrite) => {
  if (!fs.existsSync(dir)) return;
  for (const file of fs.readdirSync(dir)) {
    if (!file.endsWith(extension)) continue;
    const filePath = path.join(dir, file);
    fs.writeFileSync(filePath, rewrite(fs.readFileSync(filePath, 'utf8')));
  }
};

// Same steps as scripts/build-electron.js: the app's absolute /static paths must become relative under file://.
const prepareWebDir = () => {
  if (!fs.existsSync(path.join(appDist, 'index.html'))) {
    throw new Error('packages/bruno-app/dist is missing. Run `npm run build:web` first.');
  }
  fs.removeSync(path.join(electronDir, 'out'));
  fs.removeSync(webDir);
  fs.copySync(appDist, webDir);
  rewriteFiles(webDir, '.html', (content) => content.replace(/\/static/g, './static'));
  rewriteFiles(path.join(webDir, 'static/css'), '.css', (content) => content.replace(/\/static\/font/g, '../../static/font'));
  for (const file of fs.readdirSync(webDir)) {
    if (file.endsWith('.map')) fs.removeSync(path.join(webDir, file));
  }
};

const main = () => {
  const osFlag = OS_FLAGS[process.platform];
  if (!osFlag) throw new Error(`Unsupported platform: ${process.platform}`);
  const arch = process.argv[2] || process.arch;
  if (!ARCHES.includes(arch)) throw new Error(`Unsupported architecture: ${arch} (use ${ARCHES.join(' or ')})`);

  prepareWebDir();
  const builder = path.join(root, 'node_modules/electron-builder/cli.js');
  // The architecture goes through BUILD_ARCH, which electron-builder-config.fork.js applies to every target
  execFileSync(process.execPath, [builder, osFlag, '--config', 'electron-builder-config.fork.js', '--publish', 'never'], {
    cwd: electronDir,
    stdio: 'inherit',
    env: { ...process.env, BUILD_ARCH: arch }
  });
};

try {
  main();
} catch (error) {
  console.error(error.message);
  process.exit(1);
}
