// polished v4 semantics for the theme files, so no npm install is needed:
// integer channels, mix() floors each channel, hex out when opaque.
const NAMES = { white: '#ffffff', black: '#000000' };
function hslToRgbInt(h, s, l) {
  const conv = (x) => Math.round(x * 255);
  if (s === 0) return [conv(l), conv(l), conv(l)];
  const hp = (((h % 360) + 360) % 360) / 60;
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs((hp % 2) - 1));
  let r = 0, g = 0, b = 0;
  if (hp >= 0 && hp < 1) { r = c; g = x; } else if (hp < 2) { r = x; g = c; } else if (hp < 3) { g = c; b = x; }
  else if (hp < 4) { g = x; b = c; } else if (hp < 5) { r = x; b = c; } else { r = c; b = x; }
  const m = l - c / 2;
  return [conv(r + m), conv(g + m), conv(b + m)];
}
export function parseToRgb(color) {
  let c = String(color).trim().toLowerCase();
  if (NAMES[c]) c = NAMES[c];
  let m;
  if ((m = c.match(/^#([0-9a-f]{6})([0-9a-f]{2})?$/))) {
    const h = m[1];
    const o = { red: parseInt(h.slice(0, 2), 16), green: parseInt(h.slice(2, 4), 16), blue: parseInt(h.slice(4, 6), 16) };
    if (m[2]) o.alpha = parseFloat((parseInt(m[2], 16) / 255).toFixed(2));
    return o;
  }
  if ((m = c.match(/^#([0-9a-f])([0-9a-f])([0-9a-f])([0-9a-f])?$/))) {
    const o = { red: parseInt(m[1] + m[1], 16), green: parseInt(m[2] + m[2], 16), blue: parseInt(m[3] + m[3], 16) };
    if (m[4]) o.alpha = parseFloat((parseInt(m[4] + m[4], 16) / 255).toFixed(2));
    return o;
  }
  if ((m = c.match(/^rgba?\(\s*(\d{1,3})\s*,?\s*(\d{1,3})\s*,?\s*(\d{1,3})\s*(?:[,/]\s*([-+]?\d*\.?\d+%?)\s*)?\)$/))) {
    const o = { red: +m[1], green: +m[2], blue: +m[3] };
    if (m[4] !== undefined) o.alpha = m[4].endsWith('%') ? parseFloat(m[4]) / 100 : parseFloat(m[4]);
    return o;
  }
  if ((m = c.match(/^hsla?\(\s*(\d{0,3}\.?[0-9]+)(?:deg)?\s*,?\s*(\d{1,3}\.?[0-9]?)%\s*,?\s*(\d{1,3}\.?[0-9]?)%\s*(?:[,/]\s*([-+]?\d*\.?\d+%?)\s*)?\)$/))) {
    const [r, g, b] = hslToRgbInt(parseFloat(m[1]), parseFloat(m[2]) / 100, parseFloat(m[3]) / 100);
    const o = { red: r, green: g, blue: b };
    if (m[4] !== undefined) o.alpha = m[4].endsWith('%') ? parseFloat(m[4]) / 100 : parseFloat(m[4]);
    return o;
  }
  throw new Error('polished cannot parse ' + color);
}
function toHsl({ red, green, blue, alpha }) {
  const r = red / 255, g = green / 255, b = blue / 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return { hue: 0, saturation: 0, lightness: l, alpha };
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h;
  if (max === r) h = (g - b) / d + (g < b ? 6 : 0); else if (max === g) h = (b - r) / d + 2; else h = (r - g) / d + 4;
  return { hue: h * 60, saturation: s, lightness: l, alpha };
}
const out = ({ red, green, blue, alpha }) =>
  alpha === undefined || alpha === 1
    ? `#${[red, green, blue].map((x) => x.toString(16).padStart(2, '0')).join('')}`
    : `rgba(${red},${green},${blue},${alpha})`;
const guard = (lo, hi, v) => Math.max(lo, Math.min(hi, v));
function adjust(amount, color) {
  if (color === 'transparent') return color;
  const hsl = toHsl(parseToRgb(color));
  const [red, green, blue] = hslToRgbInt(hsl.hue, hsl.saturation, guard(0, 1, hsl.lightness + amount));
  return out({ red, green, blue, alpha: hsl.alpha });
}
export const darken = (amount, color) => adjust(-parseFloat(amount), color);
export const lighten = (amount, color) => adjust(parseFloat(amount), color);
export function rgba(first, second, third, fourth) {
  if (typeof first === 'string' && typeof second === 'number') {
    const { red, green, blue } = parseToRgb(first);
    return out({ red, green, blue, alpha: second });
  }
  if (typeof first === 'object') return out(first);
  return out({ red: first, green: second, blue: third, alpha: fourth });
}
export function mix(weight, color, otherColor) {
  if (color === 'transparent') return otherColor;
  if (otherColor === 'transparent') return color;
  if (weight === 0) return otherColor;
  const p1 = parseToRgb(color), p2 = parseToRgb(otherColor);
  const c1 = { ...p1, alpha: typeof p1.alpha === 'number' ? p1.alpha : 1 };
  const c2 = { ...p2, alpha: typeof p2.alpha === 'number' ? p2.alpha : 1 };
  const ad = c1.alpha - c2.alpha;
  const x = parseFloat(weight) * 2 - 1;
  const y = x * ad === -1 ? x : x + ad;
  const z = 1 + x * ad;
  const w1 = (y / z + 1) / 2, w2 = 1 - w1;
  return out({
    red: Math.floor(c1.red * w1 + c2.red * w2),
    green: Math.floor(c1.green * w1 + c2.green * w2),
    blue: Math.floor(c1.blue * w1 + c2.blue * w2),
    alpha: c1.alpha * parseFloat(weight) + c2.alpha * (1 - parseFloat(weight)),
  });
}
