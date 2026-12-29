use bruno_script::{run, Error, Report, State};
use std::time::{Duration, Instant};

fn sample() -> State {
    State {
        method: "GET".into(),
        url: "https://{{host}}/items?limit=1".into(),
        body: r#"{ "count": 2 }"#.into(),
        headers: vec![
            ("X-Tag".into(), "a".into()),
            ("X-Tag".into(), "b".into()),
            ("X-Old".into(), "discard".into()),
        ],
        vars: [("item".into(), "3".into())].into(),
        env: [
            ("host".into(), "example.org".into()),
            ("item".into(), "unselected".into()),
            ("url".into(), "https://{{host}}/{{item}}".into()),
        ]
        .into(),
        status: 201,
        elapsed_ms: 25,
        response: r#"{"items":[{"id":7,"name":"東京"}],"ok":true}"#.into(),
        response_headers: vec![("Content-Type".into(), "application/json".into())],
        scopes: Default::default(),
        deleted_headers: Vec::new(),
    }
}

#[test]
fn pre_request_updates_state_and_preserves_repeated_headers() {
    let mut state = sample();
    let report = run(
        &mut state,
        r#"
        expect(bru.isSafeMode()).to.be.true;
        expect(bru.getEnvVar("url")).to.equal("https://example.org/3");
        expect(bru.getAllEnvVars().url).to.equal("https://{{host}}/{{item}}");
        expect(req.method).to.equal("GET");
        req.setUrl(bru.interpolate(req.getUrl()));
        expect(req.getHost()).to.equal("example.org");
        expect(req.getPath()).to.equal("/items");
        expect(req.getQueryString()).to.equal("limit=1");
        req.setMethod("POST");
        expect(req.getBody({raw:true})).to.equal('{ "count": 2 }');
        req.setBody({...req.getBody(), id: bru.getVar('item')});
        req.deleteHeader("x-OLD");
        req.setHeader("x-new", "old");
        req.setHeader("X-New", 4);
        expect(req.getHeader("x-new")).to.equal("4");
        expect(req.headerList.count()).to.equal(3);
        console.log(req.getMethod(), req.url, req.body);
    "#,
    )
    .unwrap();
    assert_eq!(state.method, "POST");
    assert_eq!(state.url, "https://example.org/items?limit=1");
    assert_eq!(state.body, r#"{"count":2,"id":"3"}"#);
    assert_eq!(
        state.headers,
        [
            ("X-Tag".into(), "a".into()),
            ("X-Tag".into(), "b".into()),
            ("X-New".into(), "4".into()),
        ]
    );
    assert_eq!(
        report.logs,
        [r#"POST https://example.org/items?limit=1 {"count":2,"id":"3"}"#]
    );
}

#[test]
fn post_response_variables_and_tests_round_trip_across_calls() {
    let mut state = sample();
    run(
        &mut state,
        r#"
        expect(res.status).to.equal(res.getStatus());
        expect(res.headers['content-type']).to.equal(res.getHeader('CONTENT-TYPE'));
        expect(res.headerList.has("Content-Type")).to.be.true;
        bru.setEnvVar("name", res.getBody().items[0].name);
        bru.setVar("data", res("items[0]"));
        bru.setVar("id", res.body.items[0].id);
        expect(bru.getVar("id")).to.be.a("number");
        expect(bru.getVar("data").id).to.equal(7);
        bru.deleteVar("item");
        bru.deleteEnvVar("host");
        expect(bru.hasVar("item")).to.be.false;
        expect(bru.hasEnvVar("host")).to.be.false;
        res.setBody({saved:true});
    "#,
    )
    .unwrap();
    assert_eq!(state.env["name"], "東京");
    assert_eq!(state.vars["id"], "7");
    assert_eq!(state.vars["data"], r#"{"id":7,"name":"東京"}"#);
    assert!(!state.vars.contains_key("item"));
    assert!(!state.env.contains_key("host"));
    assert_eq!(state.response, r#"{"saved":true}"#);
    let report = run(
        &mut state,
        r#"
        test("status", () => expect(res.getStatus()).to.eq(201));
        test("vars", () => {
            expect(JSON.parse(bru.getVar("data")).name).to.equal(bru.getEnvVar("name"));
            expect(bru.getVar("id")).to.equal("7");
            expect(res.body.saved).to.be.true;
        });
    "#,
    )
    .unwrap();
    assert_eq!(report.passed(), 2, "{report:?}");
}

#[test]
fn assertions_are_chainable_and_unknown_assertions_fail() {
    let mut state = sample();
    let report = run(&mut state, r#"
        test("JSON", () => {
            expect(res.body).to.be.json.and.have.jsonBody("items[0].id", 7);
            expect(res.body).to.have.nested.property("items[0].name").that.is.a("string").and.not.empty;
            expect(res.body).to.include.keys("items").and.have.keys("ok", "items");
            expect(res.body).to.have.deep.property("items", [{name:"東京",id:7}]);
            expect(res.body.items).to.be.an("array").with.lengthOf(1).and.length.above(0);
            expect(res.body.items).to.deep.include({name:"東京",id:7});
            expect(res.getHeader("Content-Type")).to.contain("json").and.match(/^application/);
            expect(res.status).to.be.gte(200).and.below(300).and.within(200,299).and.oneOf([200,201]);
            expect([2,1]).to.have.members([1,2]);
            expect(res("missing")).to.be.undefined;
            expect(res("ok")).to.exist.and.be.ok;
        });
        test("wrong status", () => expect(res.status, "HTTP").to.equal(200));
        test("bad deep match", () => expect([1]).to.eql({"0":1}));
        test("typo", () => expect(false).to.be.ture);
        test("explicit exception", () => { throw new Error("bad value") });
        test("next", () => expect(1).to.not.equal("1"));
        bru.setVar("checked", true);
    "#).unwrap();
    assert_eq!((report.passed(), report.failed()), (2, 4), "{report:?}");
    assert!(report.tests[0].passed);
    assert_eq!(report.tests[1].name, "wrong status");
    assert!(report.tests[1]
        .error
        .as_ref()
        .unwrap()
        .contains("HTTP: expected 201 to equal 200"));
    assert!(report.tests[3]
        .error
        .as_ref()
        .unwrap()
        .contains("unsupported"));
    assert_eq!(report.tests[4].error.as_deref(), Some("bad value"));
    assert!(report.tests[5].passed);
    assert_eq!(state.vars["checked"], "true");
}

#[test]
fn raw_strings_and_external_data_remain_data() {
    let mut state = sample();
    state.response = "not json\n'\"; throw 'unreachable'; //\0".into();
    state
        .env
        .insert("__proto__".into(), "ordinary value".into());
    let before = state.clone();
    let report = run(
        &mut state,
        r#"
        expect(bru.getEnvVar("__proto__")).to.equal("ordinary value");
        expect(bru.getVar("constructor")).to.be.undefined;
        expect(bru.interpolate("{{absent}}")).to.equal("{{absent}}");
        console.warn(res.getBody());
        console.error(null, undefined, 4, true);
    "#,
    )
    .unwrap();
    assert_eq!(state, before);
    assert_eq!(
        report.logs,
        [before.response, "null undefined 4 true".into()]
    );
    assert_eq!(run(&mut state, " \n").unwrap(), Report::default());
}

#[test]
fn only_explicit_state_survives_and_no_host_io_is_installed() {
    let mut state = sample();
    run(&mut state, "globalThis.leaked = 42;").unwrap();
    run(
        &mut state,
        r#"
        for (const name of ["leaked", "process", "fetch", "XMLHttpRequest", "WebSocket",
                            "Deno", "Bun", "std", "os", "readFile", "setTimeout"]) {
            expect(globalThis[name], name).to.be.undefined;
        }
        expect(bru.sendRequest).to.be.undefined;
        expect(bru.getProcessEnv("PATH")).to.be.undefined;
    "#,
    )
    .unwrap();
    assert!(run(&mut state, "await import('std')").is_err());
}

#[test]
fn async_tests_settle_in_registration_order() {
    let mut state = sample();
    let report = run(
        &mut state,
        r#"
        await Promise.resolve();
        test("async", async () => {
            await Promise.resolve();
            bru.setEnvVar("settled", true);
            throw new Error("later");
        });
        test("sync", () => expect(1).to.equal(1));
        Promise.reject("handled").catch(() => {});
    "#,
    )
    .unwrap();
    assert_eq!(report.tests[0].error.as_deref(), Some("later"));
    assert!(report.tests[1].passed);
    assert_eq!(state.env["settled"], "true");
}

#[test]
fn errors_rollback_all_mutations_and_next_call_works() {
    let mut state = sample();
    let before = state.clone();
    for source in [
        "const = ;",
        "throw new Error('boom')",
        "throw 'boom'",
        "expect(1).to.equal(2)",
        "Promise.reject('failure')",
        "await new Promise(() => {})",
        "test('stuck', () => new Promise(() => {}))",
        "const x = {}; x.x = x; req.setBody(x)",
        "for(let i=0; i<1001; i++) console.log(i)",
        "function recursive(){return recursive()} recursive()",
        "new ArrayBuffer(128 * 1024 * 1024)",
    ] {
        let script =
            format!("req.setMethod('PUT'); bru.deleteAllVars(); bru.deleteAllEnvVars(); {source}");
        let error = run(&mut state, &script).expect_err(source);
        if source.contains("boom") {
            assert!(error.to_string().contains("boom"), "{error}");
        }
        assert_eq!(state, before);
    }
    run(&mut state, "req.setBody('text')").unwrap();
    assert_eq!(state.body, "text");
}

#[test]
fn input_limits_are_checked_before_evaluation() {
    let mut state = sample();
    assert!(matches!(
        run(&mut state, &"x".repeat(256 * 1024 + 1)),
        Err(Error::Limit(_))
    ));
    state.body = "x".repeat(8 * 1024 * 1024);
    assert!(matches!(run(&mut state, "true"), Err(Error::Limit(_))));
}

#[test]
fn runaway_loop_times_out_without_committing() {
    let mut state = sample();
    let start = Instant::now();
    let error = run(&mut state, "req.setMethod('PUT'); while (true) {}").unwrap_err();
    assert_eq!(error, Error::Timeout);
    assert!(start.elapsed() < scaled(Duration::from_secs(5)));
    assert_eq!(state.method, "GET");
}

#[test]
fn runaway_microtasks_time_out() {
    let error = run(
        &mut sample(),
        "function spin(){ Promise.resolve().then(spin) } spin()",
    )
    .unwrap_err();
    assert_eq!(error, Error::Timeout);
}

#[test]
fn replacing_request_headers_bodies_and_scopes() {
    let mut state = sample();
    run(
        &mut state,
        r#"
        req.setHeaders({"X-A":"value", "X-B":"drop", "X-C":"drop"});
        req.deleteHeaders(["x-b", "X-C"]);
        req.headerList.add({key:"X-A", value:"second"});
        expect(req.getHeaders()).to.eql({"X-A":"second"});
        expect(req.body.count).to.equal(2);
        req.setBody({n:3});
        expect(req.body.n).to.equal(3);
        expect(req.getBody({raw:true})).to.equal('{"n":3}');
        expect(res.body.ok).to.be.true;
        res.setBody("replaced");
        expect(res.body).to.eq("replaced");
        bru.deleteAllVars();
        bru.deleteAllEnvVars();
        expect(bru.getAllVars()).to.be.empty;
        expect(bru.getAllEnvVars()).to.be.empty;
    "#,
    )
    .unwrap();
    assert_eq!(
        state.headers,
        [
            ("X-A".into(), "value".into()),
            ("X-A".into(), "second".into())
        ]
    );
    assert_eq!(state.body, r#"{"n":3}"#);
    assert_eq!(state.response, "replaced");
    assert!(state.vars.is_empty() && state.env.is_empty());
}

#[test]
fn truncating_multibyte_logs_preserves_unicode() {
    let report = run(
        &mut sample(),
        r#"
        console.info("x".repeat(4095) + "\u{20000}");
        test("y".repeat(1023) + "\u{20000}", () => {});
    "#,
    )
    .unwrap();
    assert_eq!(report.logs[0], "x".repeat(4095));
    assert_eq!(report.tests[0].name, "y".repeat(1023));
}

#[test]
fn non_error_throws_and_unresolved_promises_are_readable() {
    let mut state = sample();
    let err = run(&mut state, "throw {message:'bad input'}").unwrap_err();
    assert_eq!(err.to_string(), "bad input");
    let err = run(&mut state, "await new Promise(() => {})").unwrap_err();
    assert_eq!(err.to_string(), "script promise did not settle");
}

#[test]
fn reads_of_missing_names_are_reported_once_in_order() {
    let mut state = State::default();
    state.vars.insert("process.env.HOME".into(), "/h".into());
    state.env.insert("e".into(), "{{inner}}".into());
    let report = run(
        &mut state,
        "bru.getVar('rv'); bru.getEnvVar('e'); bru.getProcessEnv('PE'); \
         bru.getProcessEnv('HOME'); bru.interpolate('{{x}}'); bru.getVar('rv');",
    )
    .unwrap();
    assert_eq!(report.unresolved, ["rv", "inner", "process.env.PE", "x"]);
}

#[test]
fn thrown_errors_keep_their_message_apart_from_the_stack() {
    let mut state = State::default();
    let error = run(&mut state, "throw new TypeError('bad');").unwrap_err();
    assert_eq!(error.message(), "bad");
    assert!(error.to_string().contains("bad\n"), "{error}");
}

#[test]
fn console_lines_before_a_failure_are_kept() {
    let mut state = State::default();
    let failure = bruno_script::run_logged(
        &mut state,
        "console.log('one'); console.warn('two', 2); throw new Error('boom');",
        None,
    )
    .unwrap_err();
    assert_eq!(failure.error.message(), "boom");
    assert_eq!(failure.logs, ["one", "two 2"]);
    let levels: Vec<&str> = failure.levels.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(levels, ["log", "warn"]);
    assert!(failure.levels.iter().all(|(_, at)| *at > 0));

    // A script that runs out of time keeps its lines too.
    let failure =
        bruno_script::run_logged(&mut state, "console.error('before'); for (;;) {}", None)
            .unwrap_err();
    assert_eq!(*failure.error, bruno_script::Error::Timeout);
    assert_eq!(failure.logs, ["before"]);

    // And one that hooks toJSON cannot hold the read-back open.
    let failure = bruno_script::run_logged(
        &mut state,
        "console.info('x'); Array.prototype.toJSON = function () { for (;;) {} }; throw 1;",
        None,
    )
    .unwrap_err();
    assert!(failure.logs.is_empty());
    assert!(matches!(*failure.error, bruno_script::Error::Script(_)));

    // The plain entry point still gives the bare error.
    let error =
        bruno_script::run(&mut state, "console.log('a'); throw new Error('b')").unwrap_err();
    assert_eq!(error.message(), "b");
}

/// How much slower than a developer machine the test machine may be:
/// `BRUNO_TEST_TIME_SCALE` (default 1). Every upper bound a test puts on
/// elapsed time is multiplied by it, and nothing else; CI sets it for
/// its slower, shared runners.
fn time_scale() -> f64 {
    std::env::var("BRUNO_TEST_TIME_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.)
        .unwrap_or(1.)
}

/// `bound` multiplied by [`time_scale`].
fn scaled(bound: std::time::Duration) -> std::time::Duration {
    bound.mul_f64(time_scale())
}

#[test]
fn runner_flags_reach_the_report_and_a_failure() {
    let mut state = State::default();
    let report = run(&mut state, "bru.runner.skipRequest();").unwrap();
    assert!(report.skip_request && !report.stop_execution);
    let report = run(&mut state, "bru.runner.stopExecution();").unwrap();
    assert!(!report.skip_request && report.stop_execution);
    let report = run(&mut state, "bru.setVar('a', 1);").unwrap();
    assert!(!report.skip_request && !report.stop_execution);
    // The object is Bruno's: its methods cannot be replaced.
    let report = run(
        &mut state,
        "test('frozen', () => { expect(Object.isFrozen(bru.runner)).to.equal(true); });",
    )
    .unwrap();
    assert_eq!(report.passed(), 1);
    let failure = bruno_script::run_logged(
        &mut state,
        "bru.runner.stopExecution(); throw new Error('later');",
        None,
    )
    .unwrap_err();
    assert!(failure.stop_execution && !failure.skip_request);
    assert_eq!(failure.error.message(), "later");
}

#[test]
fn thrown_errors_tell_their_name_line_and_frames() {
    let mut state = State::default();
    let err = run(
        &mut state,
        "const a = 1;\n\nfunction f() {\n  null.x;\n}\nf();\n",
    )
    .unwrap_err();
    assert_eq!(err.location(), Some((4, 3)));
    assert!(
        matches!(&err, Error::Thrown { name, .. } if name == "TypeError"),
        "{err:?}"
    );
    assert_eq!(
        err.frames().unwrap(),
        ["at f (eval_script:4:3)", "at <eval> (eval_script:6:1)"]
    );
    let err = run(&mut state, "const a = 1;\nthrow new Error('boom');\n").unwrap_err();
    assert_eq!(err.location(), Some((2, 11)));
    assert_eq!(err.message(), "boom");
    assert!(Error::Timeout.location().is_none() && Error::Timeout.frames().is_none());
}

/// Bruno's `req.__headersToDelete`: names scripts removed are reported for
/// the engine, across scripts; writing one again through the header list
/// forgets it, `req.setHeader` does not (as in bruno-js).
#[test]
fn removed_header_names_are_reported() {
    let mut state = sample();
    run(
        &mut state,
        r#"
        req.deleteHeader("User-Agent");
        req.deleteHeaders(["accept"]);
        req.headerList.remove("x-old");
        req.deleteHeader("Accept-Encoding");
        req.headerList.upsert({key: "accept-encoding", value: "identity"});
        req.setHeader("User-Agent", "mine");
    "#,
    )
    .unwrap();
    assert_eq!(state.deleted_headers, ["User-Agent", "accept", "X-Old"]);
    run(&mut state, "req.headerList.clear();").unwrap();
    assert_eq!(
        state.deleted_headers,
        ["User-Agent", "accept", "X-Old", "X-Tag", "accept-encoding"]
    );
}

/// An error a `bru` helper throws reports the user's line, not one inside
/// the engine's runtime, and its frames leave the runtime's own out.
#[test]
fn helper_errors_point_at_the_users_line() {
    let mut state = sample();
    let error = run(&mut state, "const a = 1;\n\nbru.setVar('bad name', a);\n").unwrap_err();
    assert_eq!(error.location().map(|(line, _)| line), Some(3), "{error}");
    let frames = error.frames().expect("frames");
    assert!(frames[0].contains("eval_script:3"), "{frames:?}");
    assert!(
        !frames.iter().any(|f| f.contains("runtime.js")),
        "{frames:?}"
    );
}
