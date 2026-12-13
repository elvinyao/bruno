((host, Buffer) => {
  "use strict";

  function randomBytes(size) {
    if (!Number.isSafeInteger(size) || size < 0 || size > 65536) {
      throw new RangeError("invalid random size (maximum 65536)");
    }
    return Buffer.from(host.random(size).buffer);
  }

  function getRandomValues(view) {
    if (!ArrayBuffer.isView(view) || view instanceof DataView ||
        view instanceof Float32Array || view instanceof Float64Array) {
      throw new TypeError("expected integer typed array");
    }
    new Uint8Array(view.buffer, view.byteOffset, view.byteLength).set(randomBytes(view.byteLength));
    return view;
  }

  function v4() {
    const bytes = randomBytes(16);
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    const hex = bytes.toString("hex");
    return [hex.slice(0,8), hex.slice(8,12), hex.slice(12,16), hex.slice(16,20), hex.slice(20)].join("-");
  }

  const uuid = {
    v4,
    validate: value => typeof value === "string" &&
      /^(?:[a-f0-9]{8}-[a-f0-9]{4}-[1-8][a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}|00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$/i.test(value)
  };

  function nanoid(size = 21) {
    const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
    return Array.from(randomBytes(size), byte => alphabet[byte & 63]).join("");
  }

  const names = ["MD5", "SHA1", "SHA224", "SHA256", "SHA384", "SHA512"];
  const algorithms = names.map(name => name.toLowerCase());

  function hasher(name, key) {
    const algorithm = String(name).toLowerCase().replace("-", "");
    if (!algorithms.includes(algorithm)) throw new TypeError("unsupported hash algorithm");
    const chunks = [];
    let length = 0;
    let done = false;
    return {
      update(value, encoding) {
        if (done) throw new Error("digest already called");
        const chunk = Buffer.from(value, encoding);
        if (length + chunk.length > 2097152) throw new RangeError("hash input exceeds 2 MiB");
        chunks.push(chunk);
        length += chunk.length;
        return this;
      },
      digest(encoding) {
        if (done) throw new Error("digest already called");
        done = true;
        const output = host.digest(algorithm, Buffer.concat(chunks), key);
        chunks.length = 0;
        return encoding ? host.toText(encoding.toLowerCase(), output) : Buffer.from(output.buffer);
      }
    };
  }

  const crypto = {
    randomBytes, randomUUID: v4, getRandomValues, timingSafeEqual: host.timingSafeEqual,
    getHashes: () => algorithms.slice(),
    createHash: name => hasher(name, null),
    createHmac: (name, key) => hasher(name, Buffer.from(key))
  };

  // CryptoJS represents a partial last word with a separate significant-byte count.
  class WordArray {
    constructor(bytes) { this.bytes = Buffer.from(bytes); }
    static create(words = [], size) {
      if (!Array.isArray(words)) return new WordArray(words);
      const bytes = Buffer.alloc(size ?? words.length * 4);
      for (let i = 0; i < bytes.length; i++) bytes[i] = words[i >>> 2] >>> (24 - 8 * (i % 4));
      return new WordArray(bytes);
    }
    static random(size) { return new WordArray(randomBytes(size)); }
    get sigBytes() { return this.bytes.length; }
    get words() {
      const words = [];
      for (let i = 0; i < this.sigBytes; i++) {
        words[i >>> 2] |= this.bytes[i] << (24 - 8 * (i % 4));
      }
      return words;
    }
    concat(other) {
      this.bytes = Buffer.concat([this.bytes, other.bytes]);
      return this;
    }
    clone() { return new WordArray(this.bytes); }
    toString(codec = enc.Hex) { return codec.stringify(this); }
  }

  function codec(format) {
    return {
      parse: text => new WordArray(Buffer.from(text, format)),
      stringify: data => host.toText(format === "utf8" ? "utf8-strict" : format, data.bytes)
    };
  }
  const enc = {
    Hex: codec("hex"), Base64: codec("base64"), Base64url: codec("base64url"),
    Utf8: codec("utf8"), Latin1: codec("latin1")
  };

  function bytes(value) {
    return value instanceof WordArray ? value.bytes : Buffer.from(value);
  }

  function passphrase(password, options) {
    if (typeof password !== "string" || options && Object.keys(options).length) {
      throw new TypeError("only default CryptoJS AES passphrase mode is supported");
    }
    return Buffer.from(password);
  }

  const prefix = Buffer.from("Salted__");
  const AES = {
    encrypt(message, password, options) {
      const salt = randomBytes(8);
      const encrypted = host.aes(false, bytes(message), passphrase(password, options), salt);
      return {
        ciphertext: new WordArray(encrypted),
        salt: new WordArray(salt),
        toString: () => Buffer.concat([prefix, salt, encrypted]).toString("base64")
      };
    },
    decrypt(cipher, password, options) {
      const data = Buffer.from(String(cipher), "base64");
      if (data.length < 32 || !data.subarray(0, 8).equals(prefix)) throw new TypeError("invalid AES data");
      return new WordArray(host.aes(true, data.subarray(16), passphrase(password, options), data.subarray(8, 16)));
    }
  };

  const CryptoJS = { enc, lib: {WordArray}, AES };
  for (const name of names) {
    const algorithm = name.toLowerCase();
    CryptoJS[name] = message => new WordArray(host.digest(algorithm, bytes(message), null));
    CryptoJS["Hmac" + name] = (message, key) => new WordArray(host.digest(algorithm, bytes(message), bytes(key)));
  }
  return {crypto, CryptoJS, uuid, nanoid};
})
