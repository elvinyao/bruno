((host, makeCrypto, makeUrls, lodash) => {
  "use strict";

  function encoding(label = "utf8") {
    return String(label).toLowerCase().replace("-", "").replace(/^binary$/, "latin1");
  }

  class Buffer extends Uint8Array {
    static from(value, format, length) {
      if (typeof value === "string") {
        const bytes = host.fromText(encoding(format), value.toWellFormed());
        return new Buffer(bytes.buffer);
      }
      if (value instanceof ArrayBuffer) return new Buffer(value, format, length);
      if (value?.type === "Buffer") value = value.data;
      if (!value || typeof value !== "object" ||
          (!ArrayBuffer.isView(value) && !Array.isArray(value) && !Number.isSafeInteger(value.length))) {
        throw new TypeError("expected bytes or string");
      }
      return new Buffer(value);
    }

    static alloc(size, fill = 0, format) {
      if (!Number.isSafeInteger(size) || size < 0) throw new RangeError("invalid size");
      const bytes = new Buffer(size);
      if (typeof fill === "number") return bytes.fill(fill);
      const pattern = Buffer.from(fill, format);
      if (!pattern.length) throw new TypeError("empty fill pattern");
      for (let i = 0; i < size; i++) bytes[i] = pattern[i % pattern.length];
      return bytes;
    }

    static concat(chunks, length = chunks.reduce((n, chunk) => n + chunk.length, 0)) {
      const result = Buffer.alloc(length);
      let offset = 0;
      for (const chunk of chunks) {
        if (!(chunk instanceof Uint8Array)) throw new TypeError("expected Uint8Array");
        if (offset >= length) break;
        result.set(chunk.subarray(0, length - offset), offset);
        offset += chunk.length;
      }
      return result;
    }

    static isBuffer(value) { return value instanceof Buffer; }
    static byteLength(value, format) {
      return typeof value === "string" ? Buffer.from(value, format).length : value.byteLength;
    }
    slice(start, end) { return this.subarray(start, end); }
    equals(other) { return this.length === other.length && this.every((v, i) => v === other[i]); }
    toJSON() { return { type: "Buffer", data: Array.from(this) }; }
    toString(format, start = 0, end = this.length) {
      return host.toText(encoding(format), this.subarray(Math.max(0, start), Math.max(0, end)));
    }
  }

  function btoa(value) {
    const text = String(value);
    if (/[^\x00-\xff]/.test(text)) throw new TypeError("btoa expects Latin-1");
    return Buffer.from(text, "latin1").toString("base64");
  }

  function atob(value) {
    const text = String(value);
    if (/[-_]/.test(text)) throw new TypeError("invalid base64");
    return Buffer.from(text, "base64").toString("latin1");
  }

  class TextEncoder {
    get encoding() { return "utf-8"; }
    encode(text = "") { return host.fromText("utf8", String(text).toWellFormed()); }
  }

  class TextDecoder {
    constructor(label, options = {}) {
      const format = encoding(label);
      if (!["utf8", "utf16le"].includes(format) || (options.fatal && format !== "utf8")) {
        throw new RangeError("unsupported decoder");
      }
      this.encoding = format === "utf8" ? "utf-8" : "utf-16le";
      this.fatal = !!options.fatal;
      this.ignoreBOM = !!options.ignoreBOM;
    }
    decode(input = new Uint8Array(), options = {}) {
      if (options.stream) throw new TypeError("stream decoding unavailable");
      const bytes = ArrayBuffer.isView(input)
        ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
        : new Uint8Array(input);
      const text = host.toText(this.fatal ? "utf8-strict" : encoding(this.encoding), bytes);
      return this.ignoreBOM ? text : text.replace(/^\uFEFF/, "");
    }
  }

  const {crypto, CryptoJS, uuid, nanoid} = makeCrypto(host, Buffer);
  const {URL, URLSearchParams, querystring} = makeUrls(host);
  const types = {
    isUint8Array: value => value instanceof Uint8Array,
    isArrayBuffer: value => value instanceof ArrayBuffer,
    isTypedArray: value => ArrayBuffer.isView(value) && !(value instanceof DataView),
    isDate: value => value instanceof Date,
    isMap: value => value instanceof Map,
    isSet: value => value instanceof Set,
    isRegExp: value => value instanceof RegExp,
    isPromise: value => value instanceof Promise
  };
  const zlib = {
    constants: {Z_NO_COMPRESSION: 0, Z_BEST_SPEED: 1, Z_BEST_COMPRESSION: 9, Z_DEFAULT_COMPRESSION: -1}
  };
  for (const operation of [
    "gzipSync", "gunzipSync", "deflateSync", "inflateSync", "deflateRawSync",
    "inflateRawSync", "brotliCompressSync", "brotliDecompressSync"
  ]) {
    zlib[operation] = (value, options = {}) => {
      const {level = -1, maxOutputLength = 2 ** 21} = options;
      if (!Number.isInteger(level) || level < -1 || level > 9) throw new RangeError("invalid level");
      if (!Number.isSafeInteger(maxOutputLength) || maxOutputLength < 1) throw new RangeError("invalid maxOutputLength");
      if (Object.keys(options).some(key => key !== "level" && key !== "maxOutputLength")) {
        throw new TypeError("unsupported compression option");
      }
      const input = ArrayBuffer.isView(value)
        ? new Uint8Array(value.buffer, value.byteOffset, value.byteLength)
        : Buffer.from(value);
      return new Buffer(host.compress(operation, input, level, Math.min(maxOutputLength, 2 ** 21)).buffer);
    };
  }
  const modules = new Map(Object.entries({
    "crypto-js": CryptoJS, uuid, nanoid: {nanoid}, lodash, atob, btoa
  }));
  for (const [id, value] of Object.entries({
    buffer: { Buffer, atob, btoa }, crypto, url: {URL, URLSearchParams}, querystring,
    util: {TextEncoder, TextDecoder, types}, zlib
  })) {
    modules.set(id, value);
    modules.set("node:" + id, value);
  }
  for (const [name, fn] of Object.entries(lodash)) modules.set("lodash/" + name, fn);
  for (const [name, fn] of Object.entries(CryptoJS)) {
    if (name !== "lib" && name !== "enc") {
      modules.set("crypto-js/" + name.toLowerCase().replace(/^hmac/, "hmac-"), fn);
    }
  }
  for (const [name, codec] of Object.entries(CryptoJS.enc)) {
    modules.set("crypto-js/enc-" + name.toLowerCase(), codec);
  }
  function require(id) {
    if (!modules.has(id)) throw new Error("Cannot find module " + String(id));
    return modules.get(id);
  }
  Object.assign(globalThis, {
    require, Buffer, atob, btoa, TextEncoder, TextDecoder, crypto, CryptoJS, URL, URLSearchParams, _: lodash
  });
})
