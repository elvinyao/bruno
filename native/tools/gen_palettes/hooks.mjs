// Module hooks: Bruno's theme files import `polished` and use extensionless
// relative imports, as its bundler allows. Serve the local polished shim,
// add `.js`, and read the theme files as ES modules (a few use
// `const { x } = require('polished')` beside `export default`).
const shim = new URL('./polished.mjs', import.meta.url).href;

export async function resolve(specifier, context, next) {
  if (specifier === 'polished') return { url: shim, shortCircuit: true };
  if (specifier.startsWith('.') && !/\.[cm]?js$/.test(specifier)) {
    return next(`${specifier}.js`, context);
  }
  return next(specifier, context);
}

export async function load(url, context, next) {
  if (url.includes('/src/themes/')) {
    const loaded = await next(url, { ...context, format: 'module' });
    const source = String(loaded.source).replace(
      /const\s*(\{[^}]*\})\s*=\s*require\((['"][^'"]+['"])\);?/g,
      'import $1 from $2;'
    );
    return { ...loaded, source, format: 'module', shortCircuit: true };
  }
  return next(url, context);
}
