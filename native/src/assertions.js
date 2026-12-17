// The caller supplies [expression, condition] pairs as JSON data.
function actualValue(path) {
  if (path === "res.status") return res.status;
  if (path === "res.responseTime") return res.getResponseTime();
  if (path === "res.body") return res.getBody();
  if (/^res\.headers\.[\w-]+$/.test(path)) return res.getHeader(path.slice(12));
  // Evaluate the collection's expression inside the same limited QuickJS
  // context as its test scripts. Interpolated values stay data.
  const values = { ...bru.getAllEnvVars(), ...bru.getAllVars(), req, res, bru };
  const evaluate = new Function("values", "with (values) { return (\n" + path + "\n); }");
  return evaluate(values);
}

function list(input) {
  if (input.startsWith("[") && input.endsWith("]")) input = input.slice(1, -1);
  return input.split(",").map(value => expectedValue(value.trim()));
}

function expectedValue(input) {
  if (input === "undefined") return undefined;
  if (input.length >= 2 && input.startsWith("'") && input.endsWith("'")) {
    return input.slice(1, -1);
  }
  try {
    return JSON.parse(input);
  } catch {
    return input;
  }
}

function checkAssertions(rows) {
  for (const [expression, condition] of rows) {
    const [operator, ...rest] = condition.trim().split(" ");
    test(expression + ": " + condition.trim(), () => {
      const actual = actualValue(expression);
      const input = bru.interpolate(rest.join(" ").trim());
      const value = expectedValue(input);
      switch (operator) {
        case "eq": return expect(actual).to.eql(value);
        case "neq": return expect(actual).not.to.eql(value);
        case "gt": case "gte": case "lt": case "lte":
          return expect(actual)[operator](value);
        case "contains": return expect(actual).to.include(value);
        case "notContains": return expect(actual).not.to.include(value);
        case "in": return expect(actual).to.be.oneOf(list(input));
        case "notIn": return expect(actual).not.to.be.oneOf(list(input));
        case "between": return expect(actual).to.be.within(...list(input));
        case "length": return expect(actual).to.have.lengthOf(value);
        case "matches": case "notMatches": {
          const pattern = input.startsWith("/") && input.endsWith("/") ? input.slice(1, -1) : input;
          const check = operator === "matches" ? expect(actual) : expect(actual).not;
          return check.match(new RegExp(pattern));
        }
        case "startsWith": return expect(actual.startsWith(value)).to.be.true;
        case "endsWith": return expect(actual.endsWith(value)).to.be.true;
        case "isJson": return expect(actual).to.be.json;
        case "isDefined": return expect(actual).not.to.be.undefined;
        case "isUndefined": return expect(actual).to.be.undefined;
        case "isNull": return expect(actual).to.be.null;
        case "isNotNull": return expect(actual).not.to.be.null;
        case "isTruthy": case "isTrue": return expect(actual).to.be.true;
        case "isFalsy": case "isFalse": return expect(actual).to.be.false;
        case "isEmpty": return expect(actual).to.be.empty;
        case "isNotEmpty": return expect(actual).not.to.be.empty;
        case "isString": case "isObject": case "isNumber": case "isArray": case "isBoolean":
          return expect(actual).to.be.a(operator.slice(2).toLowerCase());
        default: return expect(actual).to.equal(expectedValue(bru.interpolate(condition)));
      }
    });
  }
}
