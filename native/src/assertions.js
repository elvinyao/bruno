// The caller supplies [expression, condition] pairs as JSON data.
function actualValue(path) {
  if (path === "res.status") return res.status;
  if (path === "res.responseTime") return res.getResponseTime();
  if (path === "res.body") return res.getBody();
  if (path.startsWith("res.headers.")) return res.getHeader(path.slice(12));
  if (path.startsWith("res.body.") && !path.includes("(")) return res(path.slice(9));
  throw new Error("Unsupported assertion expression: " + path);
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
    const [operator, ...rest] = condition.split(" ");
    test(expression + " " + operator, () => {
      const actual = actualValue(expression);
      const value = expectedValue(bru.interpolate(rest.join(" ").trim()));
      switch (operator) {
        case "eq": return expect(actual).to.eql(value);
        case "neq": return expect(actual).not.to.eql(value);
        case "gt": case "gte": case "lt": case "lte":
          return expect(actual)[operator](value);
        case "contains": return expect(actual).to.include(value);
        case "notContains": return expect(actual).not.to.include(value);
        case "isDefined": return expect(actual).not.to.be.undefined;
        case "isUndefined": return expect(actual).to.be.undefined;
        case "isNull": return expect(actual).to.be.null;
        case "isNotNull": return expect(actual).not.to.be.null;
        case "isTrue": return expect(actual).to.be.true;
        case "isFalse": return expect(actual).to.be.false;
        case "isEmpty": return expect(actual).to.be.empty;
        case "isNotEmpty": return expect(actual).not.to.be.empty;
        case "isString": case "isObject": case "isNumber": case "isArray": case "isBoolean":
          return expect(actual).to.be.a(operator.slice(2).toLowerCase());
        default: throw new Error("Unsupported assertion operator: " + operator);
      }
    });
  }
}
