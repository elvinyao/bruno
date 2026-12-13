((load, enabled) => {
  "use strict";
  const builtin = globalThis.require;
  const cache = new Map();
  const names = new Map();

  // Paths in the collection's virtual filesystem use slash separators.
  function normalize(input) {
    const parts = [];
    const absolute = input.startsWith("/");
    for (const part of input.split("/")) {
      if (!part || part === ".") continue;
      if (part === "..") {
        if (parts.length && parts.at(-1) !== "..") {
          parts.pop();
          continue;
        }
        if (absolute) continue;
      }
      parts.push(part);
    }
    return (absolute ? "/" : "") + parts.join("/") || ".";
  }
  const path = {
    sep: "/", delimiter: ":", normalize,
    isAbsolute: value => value.startsWith("/"),
    join: (...parts) => normalize(parts.filter(Boolean).join("/")),
    resolve: (...parts) => parts.reduce((dir, part) => normalize(part.startsWith("/") ? part : dir + "/" + part), "/"),
    basename(value, suffix) {
      const name = value.replace(/\/+$/, "").split("/").pop();
      return suffix && name.endsWith(suffix) ? name.slice(0, -suffix.length) : name;
    },
    dirname(value) {
      const clean = value.replace(/\/+$/, "");
      const slash = clean.lastIndexOf("/");
      if (slash < 1) return value.startsWith("/") ? "/" : ".";
      return clean.slice(0, slash);
    },
    extname(value) {
      const name = path.basename(value);
      const dot = name.lastIndexOf(".");
      return dot <= 0 || name === ".." ? "" : name.slice(dot);
    },
    parse(value) {
      const base = path.basename(value);
      const ext = path.extname(value);
      const dir = value.includes("/") ? path.dirname(value) : "";
      return { root: value.startsWith("/") ? "/" : "", dir, base, ext, name: base.slice(0, base.length - ext.length) };
    },
    format({ dir, root, base, name, ext }) {
      return path.join(dir || root, base || (name || "") + (ext || ""));
    }
  };
  path.posix = path;

  const querystring = {
    escape: encodeURIComponent,
    unescape: decodeURIComponent,
    parse(text, sep = "&", eq = "=") {
      const entries = Object.create(null);
      const decode = value => decodeURIComponent(value.replace(/\+/g, " "));
      for (const part of text.split(sep)) {
        if (!part) continue;
        const [raw, ...rest] = part.split(eq);
        const key = decode(raw);
        const value = decode(rest.join(eq));
        if (!(key in entries)) entries[key] = value;
        else if (Array.isArray(entries[key])) entries[key].push(value);
        else entries[key] = [entries[key], value];
      }
      return entries;
    },
    stringify(values, sep = "&", eq = "=") {
      return Object.entries(values).flatMap(([key, item]) => {
        const prefix = encodeURIComponent(key) + eq;
        return (Array.isArray(item) ? item : [item]).map(value => prefix + encodeURIComponent(value ?? ""));
      }).join(sep);
    }
  };
  querystring.decode = querystring.parse;
  querystring.encode = querystring.stringify;

  function importModule(id, parent) {
    if (typeof id !== "string" || !id) throw new TypeError("Expected a module name");
    const relative = id.startsWith("./") || id.startsWith("../");
    if (id === "node:path" || id === "path" || id === "path/posix") return path;
    if (id === "node:querystring" || id === "querystring") return querystring;
    if (!relative && builtin) {
      try { return builtin(id); }
      catch (error) {
        if (!enabled || id.startsWith("node:")) throw error;
      }
    }
    if (!enabled) throw new Error("Enable collection modules to import " + id);
    const key = JSON.stringify([parent, id]);
    const cached = names.get(key);
    if (cache.has(cached)) return cache.get(cached).exports;
    const file = load(id, parent);
    if (!file) throw new Error("Unavailable collection module: " + id);
    const [name, source] = file;
    names.set(key, name);
    if (cache.has(name)) return cache.get(name).exports;
    const module = { exports: {} };
    cache.set(name, module);
    try {
      if (name.endsWith(".json")) {
        module.exports = JSON.parse(source);
      } else {
        const execute = new Function("module", "exports", "require", "__filename", "__dirname", source);
        const folder = name.includes("/") ? name.slice(0, name.lastIndexOf("/")) : ".";
        execute.call(module.exports, module, module.exports, child => importModule(child, name), name, folder);
      }
      return module.exports;
    } catch (error) {
      cache.delete(name);
      throw error;
    }
  }

  if (enabled || builtin) globalThis.require = id => importModule(id, "");
})
