((state, makeExpect) => {
  "use strict";
  const stringify = JSON.stringify;
  const parse = JSON.parse;

  function encode(value) {
    if (typeof value === "string") return value;
    const json = stringify(value);
    if (json === undefined) throw new TypeError("expected a string or JSON value");
    return json;
  }

  function decode(value) {
    try {
      return parse(value);
    } catch (error) {
      if (error instanceof SyntaxError) return value;
      throw error;
    }
  }

  // Parse on first use. Keep raw bytes intact unless a setter is called.
  function bodyAccess(field) {
    let parsed;
    return {
      get(options) {
        if (options?.raw) return state[field];
        if (parsed === undefined) parsed = decode(state[field]);
        return parsed;
      },
      set(value) {
        state[field] = encode(value);
        parsed = undefined;
      }
    };
  }

  // Use own properties only. Support dotted names and numeric array indexes.
  function lookup(value, path) {
    const keys = String(path).replace(/\[(\d+)\]/g, ".$1").replace(/^\./, "").split(".");
    for (const key of keys) {
      if (value == null || !Object.hasOwn(value, key)) return { found: false };
      value = value[key];
    }
    return { found: true, value };
  }

  const vars = new Map(Object.entries(state.vars));
  const env = new Map(Object.entries(state.env));
  const changedVars = new Set();
  const changedEnv = new Set();

  function clearScope(scope, changes) {
    for (const name of scope.keys()) changes.add(name);
    scope.clear();
  }

  function interpolate(value, depth = 0) {
    if (depth > 10) throw new Error("variable interpolation exceeds 10 levels");
    if (Array.isArray(value)) return value.map(item => interpolate(item, depth));
    if (value !== null && typeof value === "object") {
      return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, interpolate(item, depth)]));
    }
    if (typeof value !== "string") return value;
    return value.replace(/\{\{\s*([^{}]+?)\s*\}\}/g, (token, key) => {
      const scope = vars.has(key) ? vars : env;
      return scope.has(key) ? encode(interpolate(scope.get(key), depth + 1)) : token;
    });
  }

  function store(scope, name, value) {
    if (typeof name !== "string" || !/^[\w.-]+$/.test(name)) {
      throw new TypeError("invalid variable name");
    }
    // Snapshot objects at the call boundary, retaining types within this run.
    scope.set(name, typeof value === "string" ? value : parse(encode(value)));
    (scope === vars ? changedVars : changedEnv).add(name);
  }

  function exportScope(scope) {
    return Object.fromEntries(Array.from(scope, ([key, value]) => [key, encode(value)]));
  }

  const bru = {
    isSafeMode: () => true,
    interpolate: value => interpolate(value),
    hasVar: name => vars.has(name),
    getVar: name => interpolate(vars.get(name)),
    getAllVars: () => Object.fromEntries(vars),
    setVar: (name, value) => store(vars, name, value),
    deleteVar(name) {
      if (vars.has(name)) changedVars.add(name);
      return vars.delete(name);
    },
    deleteAllVars: () => clearScope(vars, changedVars),
    hasEnvVar: name => env.has(name),
    getEnvVar: name => interpolate(env.get(name)),
    getAllEnvVars: () => Object.fromEntries(env),
    setEnvVar: (name, value) => store(env, name, value),
    deleteEnvVar(name) {
      if (env.has(name)) changedEnv.add(name);
      return env.delete(name);
    },
    deleteAllEnvVars: () => clearScope(env, changedEnv)
  };

  // Keep the original pairs until a mutation. Object views alone lose duplicates.
  function headerList(pairs, writable) {
    const matches = name => ([key]) => key.toLowerCase() === String(name).toLowerCase();
    const all = () => pairs.map(([key, value]) => ({ key, value }));
    const list = {
      all,
      count: () => pairs.length,
      get: name => pairs.find(matches(name))?.[1],
      has: name => pairs.some(matches(name)),
      toObject: (lowercase = false) =>
        Object.fromEntries(pairs.map(([key, value]) => [lowercase ? key.toLowerCase() : key, value])),
      [Symbol.iterator]: () => all()[Symbol.iterator]()
    };
    if (writable) {
      list.remove = name => {
        const match = matches(name);
        for (let i = pairs.length - 1; i >= 0; i--) {
          if (match(pairs[i])) pairs.splice(i, 1);
        }
      };
      list.add = (key, value) => {
        if (typeof key === "object") ({ key, value } = key);
        pairs.push([String(key), String(value)]);
      };
      list.upsert = (key, value) => {
        if (typeof key === "object") ({ key, value } = key);
        list.remove(key);
        list.add(key, value);
      };
    }
    return Object.freeze(list);
  }

  function urlParts() {
    const url = state.url.replace(/^[^/?#]*:\/\//, "").split("#", 1)[0];
    const index = url.indexOf("?");
    const base = index < 0 ? url : url.slice(0, index);
    const slash = base.indexOf("/");
    return {
      host: (slash < 0 ? base : base.slice(0, slash)).split("@").pop(),
      path: slash < 0 ? "/" : base.slice(slash),
      query: index < 0 ? "" : url.slice(index + 1)
    };
  }

  const requestHeaders = headerList(state.headers, true);
  const responseHeaders = headerList(state.response_headers, false);
  const requestBody = bodyAccess("body");
  const responseBody = bodyAccess("response");
  const req = {
    get method() { return state.method; },
    get url() { return state.url; },
    get body() { return requestBody.get(); },
    get headers() { return requestHeaders.toObject(); },
    getMethod: () => state.method,
    setMethod(method) { state.method = String(method); },
    getUrl: () => state.url,
    setUrl(url) { state.url = String(url); },
    getHost: () => urlParts().host,
    getPath: () => urlParts().path,
    getQueryString: () => urlParts().query,
    getBody: requestBody.get,
    setBody: requestBody.set,
    headerList: requestHeaders,
    getHeader: requestHeaders.get,
    getHeaders: () => requestHeaders.toObject(),
    setHeader: requestHeaders.upsert,
    deleteHeader: requestHeaders.remove,
    deleteHeaders: names => names.forEach(requestHeaders.remove),
    setHeaders(headers) {
      state.headers.length = 0;
      for (const [key, value] of Object.entries(headers)) requestHeaders.add(key, value);
    }
  };

  const responseUrl = state.url;
  const res = path => path == null ? res.body : lookup(res.body, path).value;
  Object.assign(res, {
    status: state.status,
    url: responseUrl,
    headers: responseHeaders.toObject(true),
    getStatus: () => state.status,
    responseTime: state.elapsed_ms,
    getResponseTime: () => state.elapsed_ms,
    getUrl: () => responseUrl,
    getBody: responseBody.get,
    setBody: responseBody.set,
    headerList: responseHeaders,
    getHeader: responseHeaders.get,
    getHeaders: () => responseHeaders.toObject(true)
  });
  Object.defineProperty(res, "body", { get: responseBody.get });

  const logs = [];
  const tests = [];
  function display(value) {
    if (value instanceof Error) return String(value);
    try {
      return encode(value);
    } catch {
      return String(value);
    }
  }

  function clip(text, limit) {
    // A split surrogate pair would make the JSON result invalid for Rust.
    const end = text.charCodeAt(limit - 1);
    return text.slice(0, end >= 0xd800 && end <= 0xdbff ? limit - 1 : limit);
  }

  function log(...args) {
    if (logs.length >= 1000) throw new Error("console limit exceeded (1000 entries)");
    logs.push(clip(args.map(display).join(" "), 4096));
  }

  async function test(name, callback) {
    if (tests.length >= 1000) throw new Error("test limit exceeded (1000 tests)");
    const result = { name: clip(String(name), 1024), passed: null, error: null };
    tests.push(result);
    try {
      await callback();
      result.passed = true;
    } catch (error) {
      result.passed = false;
      result.error = clip(String(error?.message ?? error), 4096);
    }
  }

  Object.assign(globalThis, {
    bru, req: Object.freeze(req), res: Object.freeze(res),
    console: { log, debug: log, info: log, warn: log, error: log },
    test, expect: makeExpect(lookup, display)
  });

  return () => {
    if (tests.some(result => result.passed === null)) throw new Error("test promise did not settle");
    return stringify({
      method: state.method, url: state.url, headers: state.headers, body: state.body,
      vars: exportScope(vars), env: exportScope(env), response: state.response,
      report: { logs, tests, changed_vars: [...changedVars], changed_env: [...changedEnv] }
    });
  };
})
