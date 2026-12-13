((lookup, display) => {
  "use strict";
  const words = new Set(["to", "be", "been", "is", "that", "which", "and", "has", "have",
    "with", "at", "of", "same", "but", "does", "still", "also"]);

  function type(value) {
    return Object.prototype.toString.call(value).slice(8, -1).toLowerCase();
  }

  // Compare JSON structures by key, independently of insertion order.
  function deepEqual(left, right) {
    if (Object.is(left, right)) return true;
    if (left == null || right == null || typeof left !== "object" || typeof right !== "object") return false;
    if (type(left) !== type(right)) return false;
    if (Array.isArray(left)) {
      if (left.length !== right.length) return false;
    } else if (type(left) !== "object") {
      return false;
    }
    const keys = Object.keys(left);
    return keys.length === Object.keys(right).length &&
      keys.every(key => Object.hasOwn(right, key) && deepEqual(left[key], right[key]));
  }

  function expect(actual, message) {
    let negate = false;
    let deep = false;
    let nested = false;
    let subset = false;
    let lengthMode = false;

    function check(condition, description) {
      if (Boolean(condition) === negate) {
        const prefix = message ? String(message) + ": " : "";
        throw new Error(prefix + "expected " + display(actual).slice(0, 512) +
          (negate ? " not to " : " to ") + description);
      }
      negate = deep = nested = subset = lengthMode = false;
      return chain;
    }

    const equal = (a, b) => deep ? deepEqual(a, b) : a === b;
    const subject = () => lengthMode ? actual.length : actual;
    const isJson = () => ["array", "object"].includes(type(actual));

    function property(key, ...expected) {
      const result = nested ? lookup(actual, key) : {
        found: actual != null && Object.hasOwn(actual, key),
        value: actual?.[key]
      };
      const matches = result.found && (!expected.length || equal(result.value, expected[0]));
      check(matches, "have property " + display(key) +
        (expected.length ? " equal to " + display(expected[0]) : ""));
      return expect(result.value, message);
    }

    function include(expected) {
      let found;
      if (typeof actual === "string") found = actual.includes(expected);
      else if (Array.isArray(actual)) found = actual.some(value => equal(value, expected));
      else if (actual != null && type(expected) === "object") {
        found = Object.keys(expected).every(key => Object.hasOwn(actual, key) && equal(actual[key], expected[key]));
      } else {
        throw new TypeError("include requires a string, array or object");
      }
      return check(found, "include " + display(expected));
    }

    function keys(...names) {
      if (Array.isArray(names[0])) names = names[0];
      const found = names.every(name => Object.hasOwn(actual, name));
      return check(found && (subset || Object.keys(actual).length === names.length),
        "have keys " + display(names));
    }

    function members(expected) {
      const remaining = actual.slice();
      const found = expected.every(item => {
        const index = remaining.findIndex(value => equal(value, item));
        if (index < 0) return false;
        remaining.splice(index, 1);
        return true;
      });
      return check(found && (subset || !remaining.length), "have members " + display(expected));
    }

    function jsonBody(...args) {
      if (!args.length) return check(isJson(), "be JSON");
      if (typeof args[0] === "object") return check(deepEqual(actual, args[0]), "match " + display(args[0]));
      const result = lookup(actual, args[0]);
      return check(result.found && (args.length === 1 || deepEqual(result.value, args[1])),
        "match JSON path " + display(args));
    }

    const methods = {
      equal: value => check(equal(actual, value), "equal " + display(value)),
      eql: value => check(deepEqual(actual, value), "deeply equal " + display(value)),
      a: name => check(type(actual) === name.toLowerCase(), "be a " + name),
      instanceOf: ctor => check(actual instanceof ctor, "be an instance of " + ctor.name),
      throw(expected) {
        if (typeof actual !== "function") throw new TypeError("throw requires a function");
        try {
          actual();
        } catch (error) {
          const text = String(error?.message ?? error);
          let matches = expected === undefined;
          if (typeof expected === "string") matches = text.includes(expected);
          else if (typeof expected === "function") matches = error instanceof expected;
          else if (expected instanceof RegExp) matches = expected.test(text);
          return check(matches, "throw matching error");
        }
        return check(false, "throw");
      },
      above: n => check(subject() > n, "be above " + n),
      below: n => check(subject() < n, "be below " + n),
      least: n => check(subject() >= n, "be at least " + n),
      most: n => check(subject() <= n, "be at most " + n),
      within: (low, high) => check(subject() >= low && subject() <= high, "be within " + low + ".." + high),
      oneOf: values => check(values.some(value => equal(actual, value)), "be one of " + display(values)),
      match: regex => check(regex.test(actual), "match " + regex),
      lengthOf: n => check(actual.length === n, "have length " + n),
      satisfy: predicate => check(predicate(actual), "satisfy predicate"),
      property, include, keys, members, jsonBody
    };
    const aliases = {
      eq: "equal", equals: "equal", eqls: "eql", an: "a", matches: "match",
      greaterThan: "above", gt: "above", lessThan: "below", lt: "below",
      greaterThanOrEqual: "least", gte: "least", lessThanOrEqual: "most", lte: "most",
      length: "lengthOf", contain: "include", contains: "include", includes: "include",
      key: "keys", exist: "exists", instanceof: "instanceOf", throws: "throw"
    };

    // An unknown assertion must fail even when it is a terminal getter.
    const handler = {
      get(_, name) {
        if (name === "then" || typeof name === "symbol") return undefined;
        if (words.has(name)) return chain;
        if (Object.hasOwn(aliases, name)) name = aliases[name];
        switch (name) {
          case "not": negate = !negate; return chain;
          case "deep": deep = true; return chain;
          case "nested": nested = true; return chain;
          case "include": subset = true; return new Proxy(include, handler);
          case "lengthOf": lengthMode = true; return new Proxy(methods.lengthOf, handler);
          case "true": return check(actual === true, "be true");
          case "false": return check(actual === false, "be false");
          case "null": return check(actual === null, "be null");
          case "undefined": return check(actual === undefined, "be undefined");
          case "NaN": return check(Number.isNaN(actual), "be NaN");
          case "finite": return check(Number.isFinite(actual), "be finite");
          case "ok": return check(actual, "be truthy");
          case "exists": return check(actual != null, "exist");
          case "json": return check(isJson(), "be JSON");
          case "empty":
            if (actual == null || !["array", "string", "object"].includes(type(actual))) {
              throw new TypeError("empty requires a string, array or object");
            }
            return check(type(actual) === "object" ? !Object.keys(actual).length : !actual.length, "be empty");
          default:
            if (Object.hasOwn(methods, name)) return methods[name];
            throw new Error("unsupported assertion: " + name);
        }
      }
    };
    const chain = new Proxy({}, handler);
    return chain;
  }
  return expect;
})
