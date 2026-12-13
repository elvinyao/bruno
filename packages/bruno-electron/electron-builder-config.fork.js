// The fork's installers: upstream's targets and packaging, under an identity of our own and without signing.
// Only identity and signing fields are overridden here, so target changes upstream still apply.
const omit = require('lodash/omit');
const upstream = require('./electron-builder-config');

const PRODUCT_NAME = 'Bruno Fork';
const APP_NAME = 'bruno-fork';
const ARTIFACT_NAME = 'bruno-fork_${version}_${arch}_${os}.${ext}';
const PROTOCOLS = [{ name: PRODUCT_NAME, schemes: [APP_NAME] }];

// Upstream lists x64 and arm64 on every target, and the --x64/--arm64 CLI flags don't narrow such a list, so a
// build would also try the other architecture on the wrong hardware. BUILD_ARCH builds just the one asked for.
const BUILD_ARCH = process.env.BUILD_ARCH;
const forBuildArch = (targets) => (BUILD_ARCH ? targets.map((target) => ({ ...target, arch: [BUILD_ARCH] })) : targets);

// Upstream's signing identity, team requirement, notarization and publisher, and its pkg installer settings
const upstreamRest = omit(upstream, ['pkg']);
const upstreamMac = omit(upstream.mac, ['identity', 'requirements', 'notarize']);
const upstreamWin = omit(upstream.win, ['signtoolOptions']);

const config = {
  ...upstreamRest,
  appId: 'io.github.elvinyao.bruno-fork',
  productName: PRODUCT_NAME,
  // Electron names the userData folder after these, and Linux names the executable and the deb/rpm package after
  // `name`; upstream leaves them as "bruno", which would share the official app's settings and package.
  extraMetadata: {
    ...upstream.extraMetadata,
    name: APP_NAME,
    productName: PRODUCT_NAME,
    ...(process.env.RELEASE_VERSION ? { version: process.env.RELEASE_VERSION } : {})
  },
  // notarize.js notarizes with upstream's Apple team
  afterSign: null,
  // No native module needs building: native-reg ships N-API prebuilds for every Windows arch and compiles nothing
  // elsewhere, and node-pty comes from per-platform prebuilt packages. Rebuilding only downloads Electron headers,
  // which made the build fail whenever www.electronjs.org timed out.
  npmRebuild: false,
  mac: {
    ...upstreamMac,
    artifactName: ARTIFACT_NAME,
    // An unsigned pkg can't be installed, so only the drag-to-install formats
    target: forBuildArch(upstreamMac.target.filter(({ target }) => target !== 'pkg')),
    // Ad-hoc: Apple silicon refuses to launch an app whose signature is missing or broken
    identity: '-',
    notarize: false,
    hardenedRuntime: false,
    protocols: PROTOCOLS
  },
  linux: {
    ...upstream.linux,
    artifactName: ARTIFACT_NAME,
    target: forBuildArch(upstream.linux.target),
    protocols: PROTOCOLS,
    desktop: {
      ...upstream.linux.desktop,
      entry: { ...upstream.linux.desktop.entry, MimeType: `x-scheme-handler/${APP_NAME};` }
    }
  },
  win: {
    ...upstreamWin,
    protocols: PROTOCOLS,
    artifactName: ARTIFACT_NAME,
    // Besides the installer, a zip of the unpacked app that runs without installing (bruno-fork_<version>_<arch>_win.zip)
    target: forBuildArch([...upstreamWin.target, { target: 'zip', arch: ['x64', 'arm64'] }])
  }
};

module.exports = config;
