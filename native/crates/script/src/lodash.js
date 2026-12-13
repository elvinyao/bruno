(() => {
  "use strict";
  // JSON-oriented subset. Use own properties for both reads and writes.
  function pathKeys(object, path) {
    if (Array.isArray(path)) return path.map(String);
    if (object != null && Object.hasOwn(object, path)) return [String(path)];
    return String(path).replace(/\[(\d+)\]/g, ".$1").replace(/^\./, "").split(".");
  }

  function read(object, path) {
    const keys = pathKeys(object, path);
    for (const key of keys) {
      if (object == null || !Object.hasOwn(object, key)) return {found: false};
      object = object[key];
    }
    return {found: keys.length > 0, value: object};
  }

  function get(object, path, fallback) {
    const {value} = read(object, path);
    return value === undefined ? fallback : value;
  }

  function set(object, path, value) {
    const keys = pathKeys(object, path);
    if (keys.some(key => ["__proto__", "prototype", "constructor"].includes(key))) return object;
    let current = object;
    for (let i = 0; i < keys.length; i++) {
      const key = keys[i];
      if (i === keys.length - 1) current[key] = value;
      else {
        if (!Object.hasOwn(current, key) || !current[key] || typeof current[key] !== "object") {
          current[key] = /^\d+$/.test(keys[i + 1]) ? [] : {};
        }
        current = current[key];
      }
    }
    return object;
  }

  function isEqual(a, b) {
    if (a === b || Object.is(a, b)) return true;
    if (!a || !b || typeof a !== "object" || typeof b !== "object") return false;
    if (Array.isArray(a) !== Array.isArray(b)) return false;
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length &&
      keys.every(key => Object.hasOwn(b, key) && isEqual(a[key], b[key]));
  }

  function iteratee(fn) {
    if (fn == null) return value => value;
    if (typeof fn === "function") return fn;
    if (Array.isArray(fn)) return item => isEqual(get(item, fn[0]), fn[1]);
    if (typeof fn === "object") return item => Object.keys(fn).every(key => isEqual(get(item, key), fn[key]));
    return item => get(item, fn);
  }

  const values = obj => Object.values(obj ?? {});
  function forEach(obj, fn) {
    for (const key of Object.keys(obj ?? {})) {
      if (fn(obj[key], Array.isArray(obj) ? Number(key) : key, obj) === false) break;
    }
    return obj;
  }
  function map(obj, fn) {
    const apply = iteratee(fn);
    if (Array.isArray(obj)) return obj.map(apply);
    return Object.keys(obj ?? {}).map(key => apply(obj[key], key, obj));
  }
  function groupBy(obj, fn) {
    const key = iteratee(fn);
    const groups = Object.create(null);
    for (const item of values(obj)) (groups[key(item)] ??= []).push(item);
    return groups;
  }
  const pick = (obj, ...keys) => {
    const result = {};
    for (const key of keys.flat()) {
      const field = read(obj, key);
      if (field.found) set(result, pathKeys(obj, key), field.value);
    }
    return result;
  };
  function omit(obj, ...keys) {
    const excluded = new Set(keys.flat().map(String));
    return Object.fromEntries(Object.entries(obj).filter(([key]) => !excluded.has(key)));
  }

  return {
    get, set, has: (obj, key) => read(obj, key).found, pick, omit, isEqual,
    map, values, keys: obj => Object.keys(obj ?? {}), groupBy, forEach, each: forEach,
    filter: (obj, fn) => values(obj).filter(iteratee(fn)),
    find: (obj, fn) => values(obj).find(iteratee(fn)),
    some: (obj, fn) => values(obj).some(iteratee(fn)),
    every: (obj, fn) => values(obj).every(iteratee(fn)),
    includes: (obj, value) => (typeof obj === "string" ? obj : values(obj)).includes(value),
    uniq: items => [...new Set(items)], compact: items => items.filter(Boolean),
    first: items => items?.[0], last: items => items?.[items.length - 1],
    cloneDeep: value => value == null ? value : JSON.parse(JSON.stringify(value)),
    isArray: Array.isArray, isNil: value => value == null, isNull: value => value === null,
    isUndefined: value => value === undefined, isString: value => typeof value === "string",
    isNumber: value => typeof value === "number", isBoolean: value => typeof value === "boolean",
    isObject: value => value != null && ["object", "function"].includes(typeof value),
    isEmpty: value => value == null || Object.keys(value).length === 0,
    size: value => Object.keys(value ?? {}).length
  };
})()
