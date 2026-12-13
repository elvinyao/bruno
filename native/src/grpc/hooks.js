// Each QuickJS run gets a fresh snapshot through the native script State.
// Only before-call-start shares a writable list with the outgoing request.
const reportHookError = (() => {
  const call = req.getBody();
  const requestHeaders = req.headerList;
  const responseHeaders = res.headerList;
  const setError = res.setBody;
  delete globalThis.req;
  delete globalThis.res;

  function list(all) {
    return {
      all,
      count: () => all().length,
      get: (index = 0) => all()[index],
      map: (fn, context) => all().map(fn, context),
      find: (fn, context) => all().find(fn, context),
      filter: (fn, context) => all().filter(fn, context),
      each: (fn, context) => all().forEach(fn, context),
      reduce: (fn, ...args) => args.length
        ? all().reduce(fn.bind(args[1]), args[0])
        : all().reduce(fn),
      toJSON: all,
      [Symbol.iterator]: () => all()[Symbol.iterator]()
    };
  }

  function metadata(rows, writable = false) {
    const entries = list(() => rows.map(row => ({...row})));
    const matches = name => row =>
      row.key.toLowerCase() === String(name?.key ?? name).toLowerCase();
    const one = name => entries.all().reverse().find(matches(name));
    const check = () => {
      if (!writable) throw new Error("Metadata is read-only in this hook");
    };
    // The native runtime exports changes through the original list of pairs.
    const sync = () => {
      requestHeaders.clear();
      rows.forEach(row => requestHeaders.add(row));
    };
    const upsert = (key, value) => {
      check();
      if (typeof key !== "string" || !key) return;
      const index = rows.findIndex(matches(key));
      rows[index < 0 ? rows.length : index] = {key, value: String(value)};
      sync();
    };
    return Object.freeze({
      ...entries, idx: entries.get, one,
      get: name => one(name)?.value,
      has: name => rows.some(matches(name)),
      indexOf: item => rows.findIndex(row => matches(item)(row) &&
        (item?.value === undefined || row.value === item.value)),
      toString: () => rows.map(row => row.key + ": " + row.value).join("\n"),
      toObject: (lower = false) => Object.fromEntries(rows.map(row =>
        [lower ? row.key.toLowerCase() : row.key, row.value])),
      upsert,
      add(item) { upsert(item?.key, item?.value); },
      remove(name) {
        check();
        const index = rows.findIndex(matches(name));
        if (index >= 0) rows.splice(index, 1);
        sync();
      },
      clear() {
        check();
        rows.length = 0;
        sync();
      }
    });
  }

  const request = {
    ...call.request,
    messages: list(() => call.sent.slice()),
    metadata: metadata(requestHeaders.all(), call.phase === "grpc:before-call-start")
  };
  if (!request.protoPath) delete request.protoPath;
  if (call.phase === "grpc:before-message-send") request.message = call.message;
  bru.grpc = {request};
  if (call.phase === "grpc:after-message-receive" || call.complete) {
    const response = {
      messages: list(() => call.received.slice()),
      metadata: metadata(responseHeaders.all()),
      trailers: metadata(call.trailers.map(([key, value]) => ({key, value})))
    };
    if (call.complete) {
      response.statusCode = call.status;
      response.statusText = call.statusText;
      response.duration = call.duration;
    } else {
      response.message = JSON.parse(JSON.stringify(call.received[call.received.length - 1]));
    }
    bru.grpc.response = response;
  }
  bru.runRequest = async () => { throw new Error("bru.runRequest is unavailable in gRPC scripts"); };
  return setError;
})();
