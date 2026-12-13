(host => {
  "use strict";

  function decode(text) {
    const input = text.replace(/\+/g, " ");
    try {
      return decodeURIComponent(input);
    } catch {
      // Keep malformed percent signs literal. Decode valid octets as UTF-8.
      return input.replace(/(?:%[\da-f]{2})+/gi, run => Buffer.from(run.replace(/%/g, ""), "hex").toString());
    }
  }

  function parse(text, sep = "&", eq = "=") {
    return text.split(sep).filter(Boolean).map(pair => {
      const index = pair.indexOf(eq);
      return index < 0 ? [decode(pair), ""] : [decode(pair.slice(0,index)), decode(pair.slice(index + eq.length))];
    });
  }

  function formEncode(text) {
    return encodeURIComponent(text.toWellFormed()).replace(/%20/g, "+")
      .replace(/[!'()~]/g, char => "%" + char.charCodeAt(0).toString(16).toUpperCase());
  }

  // Preserve duplicate keys, order and the identity of a URL's live searchParams.
  const replaceQuery = new WeakMap();
  class URLSearchParams {
    #pairs;
    #commit;
    constructor(input = "", commit) {
      if (input != null && typeof input === "object") {
        const items = input[Symbol.iterator] ? input : Object.entries(input);
        this.#pairs = Array.from(items, item => {
          const pair = Array.from(item, String);
          if (pair.length !== 2) throw new TypeError("expected key/value pair");
          return pair;
        });
      } else {
        this.#pairs = parse(String(input ?? "").replace(/^\?/, ""));
      }
      this.#commit = commit;
      replaceQuery.set(this, search => { this.#pairs = parse(search.slice(1)); });
    }
    get size() { return this.#pairs.length; }
    get(name) { return this.#pairs.find(([key]) => key === String(name))?.[1] ?? null; }
    getAll(name) { return this.#pairs.filter(([key]) => key === String(name)).map(pair => pair[1]); }
    has(name, value) { return this.#pairs.some(([k,v]) => k === String(name) && (value === undefined || v === String(value))); }
    append(name, value) { this.#update(this.#pairs.concat([[String(name), String(value)]])); }
    delete(name, value) {
      this.#update(this.#pairs.filter(([k,v]) => k !== String(name) || (value !== undefined && v !== String(value))));
    }
    set(name, value) {
      const key = String(name);
      const index = this.#pairs.findIndex(pair => pair[0] === key);
      if (index < 0) return this.append(key, value);
      const pairs = this.#pairs.filter(pair => pair[0] !== key);
      pairs.splice(index, 0, [key, String(value)]);
      this.#update(pairs);
    }
    sort() { this.#update(this.#pairs.slice().sort(([a],[b]) => a < b ? -1 : a > b ? 1 : 0)); }
    #update(pairs) {
      if (this.#commit) this.#commit(this.#serialize(pairs));
      this.#pairs = pairs;
    }
    #serialize(pairs) { return pairs.map(([k,v]) => formEncode(k) + "=" + formEncode(v)).join("&"); }
    toString() { return this.#serialize(this.#pairs); }
    *entries() { for (let i = 0; i < this.size; i++) yield this.#pairs[i].slice(); }
    *keys() { for (const [key] of this) yield key; }
    *values() { for (const [,value] of this) yield value; }
    [Symbol.iterator]() { return this.entries(); }
    forEach(fn, context) { for (const [k,v] of this) fn.call(context, v, k, this); }
  }

  const parts = new WeakMap();
  class URL {
    #params;
    constructor(input, base) {
      const data = base === undefined ? host.url(String(input), "", "") : host.url(String(base), "join", String(input));
      parts.set(this, data);
      this.#params = new URLSearchParams(data.search, search => {
        parts.set(this, host.url(this.href, "search", search));
      });
    }
    get origin() { return parts.get(this).origin; }
    get searchParams() { return this.#params; }
    toString() { return this.href; }
    toJSON() { return this.href; }
    static canParse(...args) {
      try { new URL(...args); return true; } catch { return false; }
    }
  }

  for (const field of ["href","protocol","username","password","host","hostname","port","pathname","search","hash"]) {
    Object.defineProperty(URL.prototype, field, {
      get() { return parts.get(this)[field]; },
      set(value) {
        const data = field === "href" ? host.url(String(value), "", "") : host.url(this.href, field, String(value));
        parts.set(this, data);
        if (field === "href" || field === "search") replaceQuery.get(this.searchParams)(data.search);
      }
    });
  }

  const querystring = {
    parse(text, sep, eq) {
      const result = Object.create(null);
      for (const [key, value] of parse(text, sep, eq)) {
        if (!Object.hasOwn(result, key)) result[key] = value;
        else if (Array.isArray(result[key])) result[key].push(value);
        else result[key] = [result[key], value];
      }
      return result;
    },
    stringify(obj, sep = "&", eq = "=") {
      const parts = [];
      for (const [key, item] of Object.entries(obj)) {
        for (const value of Array.isArray(item) ? item : [item]) {
          const text = value == null || typeof value === "object" ? "" : String(value);
          parts.push(encodeURIComponent(key) + eq + encodeURIComponent(text));
        }
      }
      return parts.join(sep);
    },
    escape: encodeURIComponent, unescape: decodeURIComponent
  };
  querystring.decode = querystring.parse;
  querystring.encode = querystring.stringify;
  return {URL, URLSearchParams, querystring};
})
