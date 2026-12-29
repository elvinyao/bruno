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
  const globalEnv = new Map(Object.entries(state.scopes.global_env));
  // Typed variables arrive as JSON text and read back as typed values.
  const typed = new Set(state.scopes.typed.map(([scope, name]) => scope + "\u0000" + name));
  const scopeMap = scope => new Map(Object.entries(state.scopes[scope]).map(([key, value]) =>
    [key, typed.has(scope + "\u0000" + key) ? parse(value) : value]));
  const collection = scopeMap("collection");
  const folder = scopeMap("folder");
  const request = scopeMap("request");
  const scopes = [vars, request, folder, env, collection, globalEnv];
  // Names a script reads or interpolates but cannot find, as Bruno's
  // onUnresolved collector receives them.
  const unresolved = new Set();
  const miss = name => { if (unresolved.size < 1000) unresolved.add(String(name)); };
  function read(scope, name) {
    if (!scope.has(name)) miss(name);
    return interpolate(scope.get(name));
  }

  function interpolate(value, depth = 0) {
    if (depth > 10) throw new Error("variable interpolation exceeds 10 levels");
    if (Array.isArray(value)) return value.map(item => interpolate(item, depth));
    if (value !== null && typeof value === "object") {
      return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, interpolate(item, depth)]));
    }
    if (typeof value !== "string") return value;
    return value.replace(/\{\{\s*([^{}]+?)\s*\}\}/g, (token, key) => {
      const scope = scopes.find(scope => scope.has(key));
      if (!scope) {
        miss(key);
        return token;
      }
      return encode(interpolate(scope.get(key), depth + 1));
    });
  }

  function store(scope, name, value) {
    if (typeof name !== "string" || !/^[\w.-]+$/.test(name)) {
      throw new TypeError("invalid variable name");
    }
    // Snapshot objects at the call boundary, retaining types within this run.
    scope.set(name, typeof value === "string" ? value : parse(encode(value)));
  }

  function exportScope(scope) {
    return Object.fromEntries(Array.from(scope, ([key, value]) => [key, encode(value)]));
  }

  const bru = {
    isSafeMode: () => true,
    getProcessEnv: name => {
      if (!vars.has("process.env." + name)) miss("process.env." + name);
      return vars.get("process.env." + name);
    },
    interpolate: value => interpolate(value),
    getFolderVar: name => read(folder, name),
    getRequestVar: name => read(request, name),
    getEnvName: () => state.scopes.env_name ?? undefined,
    getGlobalEnvName: () => state.scopes.global_env_name ?? undefined,
    getCollectionName: () => state.scopes.collection_name ?? undefined
  };

  // Bruno's `bru.runner`: flags the collection runner reads after the
  // script. Outside a run they change nothing.
  const runner = { skip: false, stop: false };
  bru.runner = Object.freeze({
    skipRequest: () => { runner.skip = true; },
    stopExecution: () => { runner.stop = true; }
  });

  function writableScope(label, scope) {
    const changes = new Set();
    bru["has" + label] = name => scope.has(name);
    bru["get" + label] = name => read(scope, name);
    bru["getAll" + label + "s"] = () => Object.fromEntries(scope);
    bru["set" + label] = (name, value) => {
      store(scope, name, value);
      changes.add(name);
    };
    bru["delete" + label] = name => {
      if (scope.has(name)) changes.add(name);
      return scope.delete(name);
    };
    bru["deleteAll" + label + "s"] = () => {
      for (const name of scope.keys()) changes.add(name);
      scope.clear();
    };
    return changes;
  }
  const changedVars = writableScope("Var", vars);
  const changedEnv = writableScope("EnvVar", env);
  const changedGlobal = writableScope("GlobalEnvVar", globalEnv);
  const changedCollection = writableScope("CollectionVar", collection);

  // Header names scripts removed, across this request's scripts.
  const deletedHeaders = Array.isArray(state.deleted_headers) ? state.deleted_headers : [];
  state.deleted_headers = deletedHeaders;
  function trackDeleted(name) {
    if (!deletedHeaders.includes(name)) deletedHeaders.push(name);
  }
  function untrackDeleted(key) {
    const lower = key.toLowerCase();
    const i = deletedHeaders.findIndex(name => name.toLowerCase() === lower);
    if (i !== -1) deletedHeaders.splice(i, 1);
  }
  // req.setHeader / req.deleteHeader: Bruno's plain object writes, which
  // neither forget nor (for setHeader) record a removal.
  function removeHeader(name) {
    const lower = String(name).toLowerCase();
    for (let i = state.headers.length - 1; i >= 0; i--) {
      if (state.headers[i][0].toLowerCase() === lower) state.headers.splice(i, 1);
    }
  }

  // Keep the original pairs until a mutation. Object views alone lose duplicates.
  function headerList(pairs, writable) {
    function matches(name, value) {
      if (typeof name === "function") return ([key, value], i) => name({key, value}, i);
      if (name && typeof name === "object") ({key: name, value} = name);
      const lower = String(name).toLowerCase();
      return ([key, item]) => key.toLowerCase() === lower && (value === undefined || value === item);
    }
    const all = () => pairs.map(([key, value]) => ({ key, value }));
    const idx = i => pairs[i] && ({ key: pairs[i][0], value: pairs[i][1] });
    const indexOf = item => pairs.findIndex(matches(item));
    const list = {
      all, idx, indexOf,
      one: name => idx(indexOf(name)),
      count: () => pairs.length,
      get: name => pairs.find(matches(name))?.[1],
      has: (name, value) => pairs.some(matches(name, value)),
      each: (fn, context) => all().forEach(fn, context),
      find: (fn, context) => all().find(fn, context),
      filter: (fn, context) => all().filter(fn, context),
      map: (fn, context) => all().map(fn, context),
      reduce: (fn, initial, context) => all().reduce(fn.bind(context), initial),
      toJSON: all,
      toString: () => pairs.map(([key, value]) => key + ": " + value).join("\r\n"),
      toObject: (lowercase = false) =>
        Object.fromEntries(pairs.map(([key, value]) => [lowercase ? key.toLowerCase() : key, value])),
      [Symbol.iterator]: () => all()[Symbol.iterator]()
    };
    if (writable) {
      // Removed names are kept for the engine, which then leaves Bruno's
      // default header of that name off (Bruno's __headersToDelete); a
      // header written again through the list is no longer removed.
      list.remove = name => {
        const match = matches(name);
        for (let i = pairs.length - 1; i >= 0; i--) {
          if (match(pairs[i], i)) trackDeleted(pairs.splice(i, 1)[0][0]);
        }
      };
      list.add = (key, value) => {
        if (typeof key === "object") ({ key, value } = key);
        pairs.push([String(key), String(value)]);
        untrackDeleted(String(key));
      };
      list.upsert = (key, value) => {
        if (typeof key === "object") ({ key, value } = key);
        list.remove(key);
        list.add(key, value);
      };
      list.clear = () => {
        pairs.forEach(([key]) => trackDeleted(key));
        pairs.length = 0;
      };
      list.populate = items => {
        for (const item of items) if (!list.has(item.key)) list.add(item);
      };
      list.assimilate = items => {
        for (const item of items) list.upsert(item);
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
    setHeader(key, value) {
      if (typeof key === "object") ({ key, value } = key);
      removeHeader(key);
      state.headers.push([String(key), String(value)]);
    },
    deleteHeader(name) {
      removeHeader(name);
      trackDeleted(String(name));
    },
    deleteHeaders: names => names.forEach(name => req.deleteHeader(name)),
    setHeaders(headers) {
      state.headers.length = 0;
      for (const [key, value] of Object.entries(headers)) state.headers.push([String(key), String(value)]);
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

  // Each console line's level and time, for the Devtools console.
  const levels = [];
  function logAt(level) {
    return (...args) => {
      if (logs.length >= 1000) throw new Error("console limit exceeded (1000 entries)");
      logs.push(clip(args.map(display).join(" "), 4096));
      levels.push([level, Date.now()]);
    };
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
    console: {
      log: logAt("log"), debug: logAt("debug"), info: logAt("info"),
      warn: logAt("warn"), error: logAt("error")
    },
    test, expect: makeExpect(lookup, display)
  });

  const finish = () => {
    if (tests.some(result => result.passed === null)) throw new Error("test promise did not settle");
    return stringify({
      method: state.method, url: state.url, headers: state.headers, body: state.body,
      deleted_headers: deletedHeaders,
      vars: exportScope(vars), env: exportScope(env), response: state.response,
      global_env: exportScope(globalEnv), collection: exportScope(collection),
      report: {
        logs, levels, tests, changed_vars: [...changedVars], changed_env: [...changedEnv],
        changed_global_env: [...changedGlobal], changed_collection: [...changedCollection],
        unresolved: [...unresolved],
        skip_request: runner.skip, stop_execution: runner.stop
      }
    });
  };
  // What the console held when a script failed, for the Devtools console.
  const readConsole = () => stringify({
    logs, levels, skip_request: runner.skip, stop_execution: runner.stop
  });
  return [finish, readConsole];
})
