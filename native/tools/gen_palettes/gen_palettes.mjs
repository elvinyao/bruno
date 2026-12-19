// Regenerates native/src/palettes.rs from Bruno's theme objects
// (packages/bruno-app/src/themes). Needs only Node (no network, no npm
// install): `polished` is served by ./polished.mjs.
//
//   node native/tools/gen_palettes/gen_palettes.mjs
//
// Each colour is parsed as the browser does (hsl in floats, hex8 alpha
// exact); a translucent colour is blended over the theme's
// `background.base` and rounded.
import { register } from 'node:module';
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

register('./hooks.mjs', import.meta.url);
const themesUrl = new URL('../../../packages/bruno-app/src/themes/index.js', import.meta.url);
const { default: themes, themeRegistry } = await import(themesUrl.href);
const out = fileURLToPath(new URL('../../src/palettes.rs', import.meta.url));

// [field, path in the theme object, doc comment]
const FIELDS = [
  ['bg', 'background.base', 'Page background (`background.base`).'],
  ['rail', 'sidebar.bg', 'Sidebar, toolbar and status bar (`sidebar.bg`).'],
  ['crust', 'background.crust', 'Request tab strip (`background.crust`).'],
  ['lift', 'background.surface0', 'Raised fills and hovers (`background.surface0`).'],
  ['surface1', 'background.surface1', '`background.surface1`.'],
  ['surface2', 'background.surface2', '`background.surface2`.'],
  ['edge', 'border.border1', 'Hairlines and borders (`border.border1`).'],
  ['edge_strong', 'border.border2', 'Input borders on hover (`border.border2`).'],
  ['ink', 'text', 'Body text (`text`).'],
  ['muted', 'colors.text.muted', 'Secondary text (`colors.text.muted`).'],
  ['subtext', 'colors.text.subtext2', '`colors.text.subtext2`.'],
  ['faint', 'colors.text.subtext0', '`colors.text.subtext0`.'],
  ['accent', 'brand', 'Brand colour (`brand`).'],
  ['accent_text', 'primary.text', '`primary.text`.'],
  ['on_accent', 'button2.color.primary.text', 'Text on primary buttons (`button2.color.primary.text`).'],
  ['green', 'colors.text.green', 'Success (`colors.text.green`).'],
  ['red', 'colors.text.danger', 'Danger (`colors.text.danger`).'],
  ['warning', 'colors.text.warning', '`colors.text.warning`.'],
  ['blue', 'textLink', 'Links (`textLink`).'],
  ['purple', 'colors.text.purple', '`colors.text.purple`.'],
  ['yellow', 'colors.text.yellow', '`colors.text.yellow`.'],
  ['placeholder', 'input.placeholder.color', '`input.placeholder.color`.'],
  ['input_bg', 'input.bg', '`input.bg`.'],
  ['dropdown_bg', 'dropdown.bg', '`dropdown.bg`.'],
  ['dropdown_hover', 'dropdown.hoverBg', '`dropdown.hoverBg`.'],
  ['modal_bg', 'modal.body.bg', '`modal.body.bg`.'],
  ['code_bg', 'codemirror.bg', '`codemirror.bg`.'],
  ['get', 'request.methods.get'],
  ['post', 'request.methods.post'],
  ['put', 'request.methods.put'],
  ['delete', 'request.methods.delete'],
  ['patch', 'request.methods.patch'],
  ['options', 'request.methods.options'],
  ['head', 'request.methods.head'],
  ['grpc', 'request.grpc'],
  ['ws', 'request.ws'],
  ['gql', 'request.gql'],
  ['valid', 'codemirror.variable.valid', 'Defined `{{variables}}` (`codemirror.variable.valid`).'],
  ['invalid', 'codemirror.variable.invalid', 'Undefined `{{variables}}` (`codemirror.variable.invalid`).'],
  ['definition', 'codemirror.tokens.definition'],
  ['property', 'codemirror.tokens.property'],
  ['string', 'codemirror.tokens.string'],
  ['number', 'codemirror.tokens.number'],
  ['atom', 'codemirror.tokens.atom'],
  ['variable', 'codemirror.tokens.variable'],
  ['keyword', 'codemirror.tokens.keyword'],
  ['comment', 'codemirror.tokens.comment'],
  ['operator', 'codemirror.tokens.operator'],
  ['tag', 'codemirror.tokens.tag'],
  ['search_match', 'codemirror.searchMatch', '`codemirror.searchMatch`.'],
  ['search_current', 'codemirror.searchMatchActive', '`codemirror.searchMatchActive`.'],
  ['danger_bg', 'status.danger.background', '`status.danger.background` over `bg`.'],
  ['warning_bg', 'status.warning.background', '`status.warning.background` over `bg`.'],
  ['info_bg', 'status.info.background', '`status.info.background` over `bg`.'],
  ['success_bg', 'status.success.background', '`status.success.background` over `bg`.']
];

/** A CSS colour as the browser reads it: [r, g, b, alpha 0..1]. */
function css(c) {
  c = String(c).trim().toLowerCase();
  if (c === 'white') return [255, 255, 255, 1];
  if (c === 'black') return [0, 0, 0, 1];
  if (c === 'transparent') return [0, 0, 0, 0];
  let m;
  if ((m = c.match(/^#([0-9a-f]{3,8})$/))) {
    let h = m[1];
    if (h.length <= 4) h = h.split('').map((x) => x + x).join('');
    const rgb = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
    return [...rgb, h.length === 8 ? parseInt(h.slice(6), 16) / 255 : 1];
  }
  if ((m = c.match(/^rgba?\(([^)]*)\)$/))) {
    const p = m[1].split(/[\s,/]+/).filter(Boolean);
    const a = p[3] === undefined ? 1 : p[3].endsWith('%') ? parseFloat(p[3]) / 100 : parseFloat(p[3]);
    return [+p[0], +p[1], +p[2], a];
  }
  if ((m = c.match(/^hsla?\(([^)]*)\)$/))) {
    const p = m[1].split(/[\s,/]+/).filter(Boolean);
    const h = parseFloat(p[0]), s = parseFloat(p[1]) / 100, l = parseFloat(p[2]) / 100;
    const a = p[3] === undefined ? 1 : p[3].endsWith('%') ? parseFloat(p[3]) / 100 : parseFloat(p[3]);
    const k = (n) => (n + h / 30) % 12;
    const aa = s * Math.min(l, 1 - l);
    const f = (n) => l - aa * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
    return [f(0) * 255, f(8) * 255, f(4) * 255, a];
  }
  throw new Error(`cannot parse colour ${c}`);
}

const get = (o, path) => path.split('.').reduce((x, k) => (x == null ? x : x[k]), o);

const lines = [
  "//! Bruno's themes (`packages/bruno-app/src/themes`), each reduced to the",
  '//! colours Bruno Native paints with. Generated from the JS theme objects by',
  '//! `tools/gen_palettes/gen_palettes.mjs`; do not edit by hand. Translucent',
  "//! colours are blended over the theme's `background.base`.",
  '',
  'use eframe::egui::Color32;',
  '',
  '#[derive(Clone, Copy, Debug, PartialEq, Eq)]',
  'pub enum Mode {',
  '    Light,',
  '    Dark,',
  '}',
  '',
  '#[derive(Clone, Copy, Debug, PartialEq)]',
  'pub struct Palette {'
];
for (const [field, , doc] of FIELDS) {
  if (doc) lines.push(`    /// ${doc}`);
  lines.push(`    pub ${field}: Color32,`);
}
const ids = Object.keys(themeRegistry);
lines.push(
  '}',
  '',
  'pub struct Theme {',
  "    pub id: &'static str,",
  "    pub name: &'static str,",
  '    pub mode: Mode,',
  '    pub palette: Palette,',
  '}',
  '',
  "/// In the order of Bruno's theme registry.",
  `pub const THEMES: [Theme; ${ids.length}] = [`
);
for (const id of ids) {
  const meta = themeRegistry[id];
  const theme = themes[id];
  const bg = css(get(theme, 'background.base'));
  const mode = meta.mode === 'light' ? 'Light' : 'Dark';
  lines.push('    Theme {', `        id: "${id}",`, `        name: "${meta.name}",`, `        mode: Mode::${mode},`, '        palette: Palette {');
  for (const [field, path] of FIELDS) {
    const value = get(theme, path);
    if (value == null) throw new Error(`${id}: no ${path}`);
    const [r, g, b, a] = css(value);
    const rgb = [r, g, b].map((x, i) => Math.round(x * a + bg[i] * (1 - a)));
    lines.push(`            ${field}: Color32::from_rgb(${rgb.join(', ')}),`);
  }
  lines.push('        },', '    },');
}
lines.push('];');
writeFileSync(out, `${lines.join('\n')}\n`);
console.log(`wrote ${ids.length} themes to ${out}`);
