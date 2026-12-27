//! B17: the mock server end to end, over loopback only: every server
//! binds 127.0.0.1 port 0 and is stopped at the end.
use super::file::{Condition, HttpRoute, Pair, Route};
use super::routes::{self, route_map};
use super::server::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn route(name: &str, method: &str, url: &str) -> HttpRoute {
    let mut r = HttpRoute {
        uid: format!("uid-{name}"),
        name: name.into(),
        ..Default::default()
    };
    r.request.method = method.into();
    r.request.url = url.into();
    r
}

fn condition(target: &str, key: &str, operator: &str, value: &str) -> Condition {
    Condition {
        target: target.into(),
        key: key.into(),
        operator: operator.into(),
        value: value.into(),
    }
}

fn routes() -> Vec<Route> {
    let mut user = route("Any user", "GET", "/users/:id");
    user.response.content = "{\"id\":\"any\"}".into();
    let mut vip = route("VIP user", "GET", "/users/:id");
    vip.rules.conditions = vec![condition("path", "id", "eq", "5")];
    vip.response.content = "{\"vip\":true}".into();
    vip.response.headers = vec![Pair::new("X-Tier", "gold")];
    let mut admin = route("Admin create", "POST", "/users");
    admin.rules.conditions = vec![condition("body", "$.role", "eq", "admin")];
    admin.response.status = 201;
    admin.response.content = "created".into();
    admin.response.body_type = "text".into();
    let mut empty = route("Gone", "DELETE", "/users/:id");
    empty.response.status = 204;
    let mut bad = route("Bad header", "GET", "/bad");
    bad.response.headers = vec![Pair::new("X-Bad", "a\nb")];
    let mut tagged = route("Tagged", "GET", "/search");
    tagged.rules.conditions = vec![condition("query", "tag", "contains", "b")];
    tagged.response.content = "[]".into();
    let mut ruled_only = route("Need header", "GET", "/strict");
    ruled_only.rules.conditions = vec![condition("header", "x-key", "eq", "1")];
    vec![
        Route::Http(user),
        Route::Http(vip),
        Route::Http(admin),
        Route::Http(empty),
        Route::Http(bad),
        Route::Http(tagged),
        Route::Http(ruled_only),
    ]
}

struct Fixture {
    runtime: tokio::runtime::Runtime,
    servers: Servers,
    base: String,
    notified: Arc<AtomicUsize>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.servers.stop_all();
    }
}

fn start(delay: u64) -> Fixture {
    let runtime = runtime();
    let mut servers = Servers::default();
    servers.ephemeral = true;
    let notified = Arc::new(AtomicUsize::new(0));
    let counter = notified.clone();
    let (port, base) = servers
        .start(
            &runtime,
            "m1",
            4999,
            route_map(&routes()),
            delay,
            Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .unwrap();
    assert_ne!(port, 4999);
    assert_eq!(base, format!("http://localhost:{port}"));
    Fixture {
        runtime,
        servers,
        base: format!("http://127.0.0.1:{port}"),
        notified,
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

#[test]
fn a_matching_route_answers_with_express_headers() {
    let f = start(0);
    let (status, headers, body) = f.runtime.block_on(async {
        let r = client()
            .get(format!("{}/users/5", f.base))
            .send()
            .await
            .unwrap();
        (
            r.status().as_u16(),
            r.headers().clone(),
            r.text().await.unwrap(),
        )
    });
    assert_eq!(status, 200);
    assert_eq!(body, "{\"vip\":true}");
    assert_eq!(headers["content-type"], "application/json; charset=utf-8");
    assert_eq!(headers["x-tier"], "gold");
    assert_eq!(headers["x-powered-by"], "Express");
    assert_eq!(headers["access-control-allow-origin"], "*");
    assert_eq!(headers["etag"], weak_etag(b"{\"vip\":true}").as_str());
    assert_eq!(headers["content-length"], "12");
    // Other ids take the response without rules.
    let body = f.runtime.block_on(async {
        client()
            .get(format!("{}/users/7/", f.base))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    });
    assert_eq!(body, "{\"id\":\"any\"}");
    let log = f.servers.log("m1");
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].matched_name.as_deref(), Some("VIP user"));
    assert_eq!(log[0].matched_uid.as_deref(), Some("uid-VIP user"));
    assert_eq!(log[1].path, "/users/7");
    let trace = log[1].trace.as_ref().unwrap();
    assert_eq!(trace.route_key, "GET /users/7");
    assert_eq!(trace.selection_reason, Some("fallback"));
    assert!(f.notified.load(Ordering::SeqCst) >= 2);
}

#[test]
fn unknown_routes_and_unmet_rules_get_404_with_the_routes() {
    let f = start(0);
    let (status, body) = f.runtime.block_on(async {
        let r = client()
            .get(format!("{}/nothing?x=1", f.base))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    });
    assert_eq!(status, 404);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["error"], "No mock response found");
    assert_eq!(json["path"], "/nothing");
    assert_eq!(json["hint"], "Create a mock response for this route");
    assert_eq!(json["availableRoutes"][0], "DELETE /users/:id");
    let (status, body) = f.runtime.block_on(async {
        let r = client()
            .get(format!("{}/strict", f.base))
            .header("x-key", "2")
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    });
    assert_eq!(status, 404);
    assert!(body.contains("No matching mock response"), "{body}");
    let log = f.servers.log("m1");
    assert_eq!(
        log[0].trace.as_ref().unwrap().failure_reason,
        Some("no_route")
    );
    let trace = log[1].trace.as_ref().unwrap();
    assert_eq!(trace.failure_reason, Some("no_rule_match"));
    let actual = &trace.candidates[0].conditions[0].actual;
    assert_eq!(actual, &Some(serde_json::Value::String("2".into())));
    assert!(!log[1].matched);
}

#[test]
fn bodies_queries_and_methods_are_matched() {
    let f = start(0);
    let c = client();
    let results = f.runtime.block_on(async {
        let mut out = Vec::new();
        let r = c
            .post(format!("{}/users", f.base))
            .header("content-type", "application/json")
            .body("{\"role\":\"admin\"}")
            .send()
            .await
            .unwrap();
        out.push((
            r.status().as_u16(),
            r.headers().get("content-type").cloned(),
            r.text().await.unwrap(),
        ));
        let r = c
            .post(format!("{}/users", f.base))
            .header("content-type", "application/json")
            .body("{bad")
            .send()
            .await
            .unwrap();
        out.push((r.status().as_u16(), None, String::new()));
        let r = c
            .get(format!("{}/search?tag=a&tag=b", f.base))
            .send()
            .await
            .unwrap();
        out.push((r.status().as_u16(), None, r.text().await.unwrap()));
        let r = c
            .delete(format!("{}/users/1", f.base))
            .send()
            .await
            .unwrap();
        out.push((r.status().as_u16(), None, r.text().await.unwrap()));
        out
    });
    assert_eq!(results[0].0, 201);
    assert_eq!(results[0].1.as_ref().unwrap(), "text/plain; charset=utf-8");
    assert_eq!(results[0].2, "created");
    assert_eq!(results[1].0, 400);
    assert_eq!((results[2].0, results[2].2.as_str()), (200, "[]"));
    assert_eq!((results[3].0, results[3].2.as_str()), (204, ""));
    // The malformed body never reached the matcher.
    assert_eq!(f.servers.log("m1").len(), 3);
}

#[test]
fn options_preflights_answer_204() {
    let f = start(0);
    let (status, headers) = f.runtime.block_on(async {
        let r = client()
            .request(reqwest::Method::OPTIONS, format!("{}/users/1", f.base))
            .header("origin", "http://app")
            .header("access-control-request-method", "PUT")
            .header("access-control-request-headers", "x-a")
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.headers().clone())
    });
    assert_eq!(status, 204);
    assert_eq!(headers["access-control-allow-methods"], "PUT");
    assert_eq!(headers["access-control-allow-headers"], "x-a");
    let log = f.servers.log("m1");
    assert_eq!(log[0].matched_name.as_deref(), Some("CORS preflight"));
    assert!(log[0].matched);
    assert_eq!(log[0].status, 204);
}

#[test]
fn a_bad_header_is_a_500_with_the_error_logged() {
    let f = start(0);
    let (status, body) = f.runtime.block_on(async {
        let r = client()
            .get(format!("{}/bad", f.base))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    });
    assert_eq!(status, 500);
    assert!(
        body.contains("Invalid character in header content"),
        "{body}"
    );
    let log = f.servers.log("m1");
    assert_eq!(log[0].status, 500);
    assert!(log[0].error.is_some());
}

#[test]
fn an_etag_the_client_has_is_a_304() {
    let f = start(0);
    let status = f.runtime.block_on(async {
        client()
            .get(format!("{}/users/5", f.base))
            .header("if-none-match", weak_etag(b"{\"vip\":true}"))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    });
    assert_eq!(status, 304);
}

#[test]
fn the_delay_holds_each_response() {
    let f = start(120);
    let started = std::time::Instant::now();
    f.runtime.block_on(async {
        client()
            .get(format!("{}/users/1", f.base))
            .send()
            .await
            .unwrap();
    });
    assert!(started.elapsed() >= Duration::from_millis(120));
    let log = f.servers.log("m1");
    assert_eq!(log[0].delay, 120);
    assert!(log[0].duration >= 120);
}

#[test]
fn stop_closes_the_port_and_refresh_changes_the_routes() {
    let mut f = start(0);
    let port: u16 = f.base.rsplit(':').next().unwrap().parse().unwrap();
    assert!(!port_free(port));
    let mut only = route("Only", "GET", "/only");
    only.response.content = "only".into();
    f.servers.set_routes("m1", route_map(&[Route::Http(only)]));
    let body = f.runtime.block_on(async {
        client()
            .get(format!("{}/only", f.base))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    });
    assert_eq!(body, "only");
    f.servers.clear_log("m1");
    assert!(f.servers.log("m1").is_empty());
    assert!(f.servers.stop("m1"));
    let start = std::time::Instant::now();
    while f.servers.status("m1") == Status::Stopping {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(f.servers.status("m1"), Status::Stopped);
    assert!(port_free(port));
}

#[test]
fn a_port_held_elsewhere_refuses_to_start() {
    let runtime = runtime();
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = u32::from(held.local_addr().unwrap().port());
    let mut servers = Servers::default();
    let err = servers
        .start(&runtime, "m", port, Vec::new(), 0, Arc::new(|| {}))
        .unwrap_err();
    assert_eq!(
        err,
        format!("Port {port} is already in use on this system.")
    );
    assert_eq!(
        servers.check_port(port, None, &[]),
        Err(PortProblem::System)
    );
    assert_eq!(
        servers.check_port(port + 1, None, &[port + 1]),
        Err(PortProblem::BrunoConfig)
    );
    assert_eq!(servers.check_port(0, None, &[]), Err(PortProblem::Invalid));
    assert_eq!(
        port_message(PortProblem::Bruno, 4000),
        "Port 4000 is already used by another mock server in Bruno."
    );
    let suggested = servers.suggest_port(port, &[]).unwrap();
    assert!(suggested > port);
    assert_eq!(port_range_error(""), Some("Port is required"));
    assert_eq!(port_range_error("4.5"), Some("Port must be a whole number"));
    assert_eq!(port_range_error("0"), Some("Port must be at least 1"));
    assert_eq!(
        port_range_error("70000"),
        Some("Port must be 65535 or less")
    );
    assert_eq!(port_range_error("4000"), None);
    // A second running server cannot take a running one's port.
    let mut f = start(0);
    let taken: u32 = f.base.rsplit(':').next().unwrap().parse().unwrap();
    assert_eq!(
        f.servers.check_port(taken, Some("other"), &[]),
        Err(PortProblem::Bruno)
    );
    // Its own port is fine while it runs.
    assert_eq!(f.servers.check_port(taken, Some("m1"), &[]), Ok(()));
    f.servers.stop_all();
}

#[test]
fn try_sends_the_demo_request() {
    let f = start(0);
    let port: u32 = f.base.rsplit(':').next().unwrap().parse().unwrap();
    let mut vip = routes::DemoRequest {
        url: "/users/5".into(),
        method: "GET".into(),
        ..Default::default()
    };
    let result = f
        .runtime
        .block_on(try_request(routes::try_request(port, &vip)))
        .unwrap();
    assert_eq!(result.status, 200);
    assert_eq!(result.status_text, "OK");
    assert_eq!(result.body, "{\"vip\":true}");
    assert!(result.url.starts_with("http://localhost:"));
    vip.url = "/nothing".into();
    let result = f
        .runtime
        .block_on(try_request(routes::try_request(port, &vip)))
        .unwrap();
    assert_eq!(result.status, 404);
}

#[test]
fn query_strings_parse_as_qs_does() {
    let q = parse_query("a=1&a=2&b[]=x&c[d]=e&plus=a+b&enc=%41&bad=%E0");
    assert_eq!(q["a"], serde_json::json!(["1", "2"]));
    assert_eq!(q["b"], serde_json::json!(["x"]));
    assert_eq!(q["c"], serde_json::json!({"d": "e"}));
    assert_eq!(q["plus"], "a b");
    assert_eq!(q["enc"], "A");
    assert_eq!(q["bad"], "%E0");
    assert_eq!(request_path("/a/b/?x=1"), "/a/b");
    assert_eq!(request_path("/"), "/");
    let headers = header_map(&[
        ("X-A".into(), "1".into()),
        ("x-a".into(), "2".into()),
        ("Host".into(), "h1".into()),
        ("host".into(), "h2".into()),
    ]);
    assert_eq!(headers["x-a"], "1, 2");
    assert_eq!(headers["host"], "h1");
    assert_eq!(
        with_charset("Application/JSON").unwrap(),
        "application/json; charset=utf-8"
    );
    assert_eq!(
        with_charset("text/plain; charset=latin1; b=2").unwrap(),
        "text/plain; b=2; charset=utf-8"
    );
    assert!(with_charset("nonsense").is_err());
    assert_eq!(weak_etag(b""), "W/\"0-2jmj7l5rSw0yVb/vlWAYkK/YBwk\"");
    assert_eq!(
        http_date(std::time::UNIX_EPOCH + Duration::from_secs(784_111_777)),
        "Sun, 06 Nov 1994 08:49:37 GMT"
    );
}
