// Evaluate a phase in one bounded QuickJS invocation. Overwriting an existing
// name retains its original evaluation position, as in Bruno's scope merge.
function setResponseVariables(entries) {
  const context = { ...bru.getAllEnvVars(), ...bru.getAllVars() };
  for (const [key, value] of Object.entries(context)) {
    if (!(key in globalThis)) globalThis[key] = value;
  }
  for (const [name, expression] of new Map(entries)) {
    try {
      const value = (0, eval)("(" + expression + "\n)");
      if (value instanceof Promise) throw new Error("Expected a synchronous expression");
      bru.setVar(name, value);
    } catch (error) {
      test("Post Response variable " + name, () => { throw error; });
    }
  }
}
