//! B17: the mock server's request reader over raw sockets, against what
//! Node 22's http server does with the same bytes (malformed and
//! oversize heads, chunked bodies, Content-Length and Transfer-Encoding
//! conflicts, Expect, pipelining, its time limits). Servers bind
//! 127.0.0.1 port 0 and stop at the end.
use super::file::{HttpRoute, Pair, Route};
use super::routes::route_map;
use super::server::*;
use std::io::{Read as _, Write as _};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

fn route(method: &str, url: &str, status: i64, body: &str) -> Route {
    let mut r = HttpRoute {
        uid: format!("uid-{url}"),
        name: format!("{method} {url}"),
        ..Default::default()
    };
    r.request.method = method.into();
    r.request.url = url.into();
    r.response.status = status;
    r.response.content = body.into();
    r.response.body_type = "text".into();
    Route::Http(r)
}

fn routes() -> Vec<Route> {
    let mut dated = route("GET", "/dated", 200, "d");
    if let Route::Http(r) = &mut dated {
        r.response.headers = vec![Pair::new("Date", "Mon, 01 Jan 2001 00:00:00 GMT")];
    }
    vec![
        route("POST", "/echo", 201, "created"),
        route("GET", "/ok", 200, "ok"),
        route("GET", "/early", 150, "never sent"),
        dated,
    ]
}

struct Fixture {
    servers: Servers,
    port: u16,
    _runtime: tokio::runtime::Runtime,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.servers.stop_all();
    }
}

fn start_with(timeouts: Timeouts) -> Fixture {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let mut servers = Servers::default();
    servers.ephemeral = true;
    servers.timeouts = timeouts;
    let (port, _) = servers
        .start(
            &runtime,
            "wire",
            4999,
            route_map(&routes()),
            0,
            std::sync::Arc::new(|| {}),
        )
        .unwrap();
    Fixture {
        servers,
        port,
        _runtime: runtime,
    }
}

fn start() -> Fixture {
    start_with(Timeouts::default())
}

fn connect(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s
}

/// Everything the server writes until it closes (or 5 s).
fn all(s: &mut TcpStream) -> String {
    let mut out = Vec::new();
    let mut chunk = [0u8; 65536];
    loop {
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Send `raw` (the server may close before all of it is taken) and read
/// to the close.
fn send(port: u16, raw: &[u8]) -> String {
    let mut s = connect(port);
    let _ = s.write_all(raw);
    all(&mut s)
}

fn status(text: &str) -> u16 {
    text.get(9..12).and_then(|c| c.parse().ok()).unwrap_or(0)
}

const BARE_400: &str = "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n";

#[test]
fn malformed_heads_get_nodes_bare_400() {
    let f = start();
    for raw in [
        &b"get /ok HTTP/1.1\r\nHost: x\r\n\r\n"[..],
        b"FOO /ok HTTP/1.1\r\nHost: x\r\n\r\n",
        b"GET\t/ok HTTP/1.1\r\nHost: x\r\n\r\n",
        b"GET /ok HTTP/1.1 \r\nHost: x\r\n\r\n",
        b"GET /ok http/1.1\r\nHost: x\r\n\r\n",
        b"GET /ok HTTP/1.2\r\nHost: x\r\n\r\n",
        b"GET /ok HTTP/1.1\nHost: x\n\n",
        b"GET /ok HTTP/1.1\r\nHost: x\nX: y\r\n\r\n",
        b"GET /o\x7fk HTTP/1.1\r\nHost: x\r\n\r\n",
        b"GET /ok HTTP/1.1\r\nBad Header: x\r\n\r\n",
    ] {
        assert_eq!(
            send(f.port, raw),
            BARE_400,
            "{}",
            String::from_utf8_lossy(raw)
        );
    }
    // Leading empty lines and extra spaces in the request line are taken.
    let ok = send(
        f.port,
        b"\r\n\r\nGET  /ok  HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status(&ok), 200, "{ok}");
    assert!(ok.ends_with("ok"));
}

#[test]
fn connect_is_dropped_without_an_answer() {
    let f = start();
    assert_eq!(send(f.port, b"CONNECT h:1 HTTP/1.1\r\nHost: h\r\n\r\n"), "");
}

#[test]
fn content_length_and_transfer_encoding_conflicts_are_a_400() {
    let f = start();
    let post = |extra: &str, body: &str| {
        send(
            f.port,
            format!("POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\n{extra}Connection: close\r\n\r\n{body}")
                .as_bytes(),
        )
    };
    for (extra, body) in [
        ("Content-Length: 3\r\nContent-Length: 3\r\n", "abc"),
        ("Content-Length: 1,1\r\n", "a"),
        ("Content-Length: abc\r\n", ""),
        ("Content-Length: -1\r\n", ""),
        ("Content-Length: 99999999999999999999999\r\n", "a"),
        (
            "Content-Length: 3\r\nTransfer-Encoding: chunked\r\n",
            "3\r\nabc\r\n0\r\n\r\n",
        ),
        ("Transfer-Encoding: gzip\r\n", ""),
        ("Transfer-Encoding: chunked, gzip\r\n", ""),
        (
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n",
            "0\r\n\r\n",
        ),
    ] {
        assert_eq!(post(extra, body), BARE_400, "{extra}");
    }
    // Spaces round a length and gzip before chunked are fine.
    assert_eq!(status(&post("Content-Length:  3 \r\n", "abc")), 201);
    assert_eq!(
        status(&post(
            "Transfer-Encoding: gzip, chunked\r\n",
            "3\r\nabc\r\n0\r\n\r\n"
        )),
        201
    );
}

fn chunked(body: &[u8]) -> Vec<u8> {
    let mut raw = b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
    raw.extend_from_slice(body);
    raw
}

#[test]
fn chunk_sizes_that_overflow_or_are_malformed_are_a_400() {
    let f = start();
    for body in [
        &b"FFFFFFFFFFFFFFFFFF\r\n"[..],
        b"10000000000000000\r\n",
        b"\r\nabc\r\n0\r\n\r\n",
        b"3 \r\nabc\r\n0\r\n\r\n",
        b"3 ;a=b\r\nabc\r\n0\r\n\r\n",
        b"x\r\n",
        b"3\r\nabcX\r\n0\r\n\r\n",
        b"3\nabc\r\n0\r\n\r\n",
    ] {
        assert_eq!(
            send(f.port, &chunked(body)),
            BARE_400,
            "{}",
            String::from_utf8_lossy(body)
        );
    }
    // Leading zeros and extensions are read.
    let r = send(
        f.port,
        &chunked(b"00000000000000000003;a=b\r\nabc\r\n0\r\nT: 1\r\n\r\n"),
    );
    assert_eq!(status(&r), 201, "{r}");
}

#[test]
fn a_chunk_size_at_the_top_of_u64_is_too_large_not_a_panic() {
    let f = start();
    // Read by body-parser: over its limit, Express's 413 page.
    let r = send(f.port, &chunked(b"FFFFFFFFFFFFFFFF\r\n"));
    assert_eq!(status(&r), 413, "{r}");
    assert!(r.contains("Access-Control-Allow-Origin: *"));
    assert!(r.contains("PayloadTooLargeError: request entity too large"));
    // Ten megabytes and one byte over two chunks.
    let mut body = format!("{:x}\r\n", 10 * 1024 * 1024).into_bytes();
    body.extend(std::iter::repeat_n(b'a', 10 * 1024 * 1024));
    body.extend_from_slice(b"\r\n1\r\n");
    assert_eq!(status(&send(f.port, &chunked(&body))), 413);
    // The server still answers.
    assert_eq!(
        status(&send(
            f.port,
            b"GET /ok HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
        )),
        200
    );
}

#[test]
fn chunk_extensions_and_trailers_are_capped() {
    let f = start();
    let mut long = b"3;".to_vec();
    long.extend(std::iter::repeat_n(b'e', 20_000));
    long.extend_from_slice(b"\r\nabc\r\n0\r\n\r\n");
    assert_eq!(
        send(f.port, &chunked(&long)),
        "HTTP/1.1 413 Payload Too Large\r\nConnection: close\r\n\r\n"
    );
    // A line that never ends stops at the cap, not at the client's will.
    let mut s = connect(f.port);
    s.write_all(&chunked(b"3;")).unwrap();
    let start = Instant::now();
    for _ in 0..40 {
        if s.write_all(&[b'e'; 1024]).is_err() {
            break;
        }
    }
    assert!(all(&mut s).starts_with("HTTP/1.1 413 "));
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(3)));
    let mut trailers = b"3\r\nabc\r\n0\r\n".to_vec();
    for i in 0..20 {
        trailers.extend_from_slice(format!("X-T{i}: {}\r\n", "v".repeat(1000)).as_bytes());
    }
    trailers.extend_from_slice(b"\r\n");
    assert_eq!(
        send(f.port, &chunked(&trailers)),
        "HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n"
    );
}

#[test]
fn heads_over_the_limit_are_a_431_however_they_arrive() {
    let f = start();
    let big = |n: usize| {
        format!(
            "GET /ok HTTP/1.1\r\nX: {}\r\nConnection: close\r\n\r\n",
            "v".repeat(n)
        )
        .into_bytes()
    };
    // Node counts the target, names and values: 3 + 1 + 10 + 1 + 5 + n.
    let fits = 16383 - (3 + 1 + 10 + 5);
    assert_eq!(status(&send(f.port, &big(fits))), 200);
    let over = "HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n";
    assert_eq!(send(f.port, &big(fits + 1)), over);
    // In small writes too.
    let mut s = connect(f.port);
    for part in big(40_000).chunks(1000) {
        if s.write_all(part).is_err() {
            break;
        }
    }
    assert_eq!(all(&mut s), over);
}

#[test]
fn a_thousand_header_lines_are_taken_and_one_more_is_a_431() {
    let f = start();
    let with = |n: usize| {
        let mut raw = String::from("GET /ok HTTP/1.1\r\nConnection: close\r\n");
        for _ in 1..n {
            raw.push_str("X: v\r\n");
        }
        raw.push_str("\r\n");
        raw.into_bytes()
    };
    assert_eq!(status(&send(f.port, &with(1000))), 200);
    assert_eq!(status(&send(f.port, &with(1001))), 431);
}

#[test]
fn expect_continue_is_answered_and_other_expectations_are_a_417() {
    let f = start();
    let mut s = connect(f.port);
    s.write_all(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nContent-Length: 3\r\nExpect: 100-Continue\r\nConnection: close\r\n\r\n").unwrap();
    let mut first = [0u8; 25];
    s.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"HTTP/1.1 100 Continue\r\n\r\n");
    s.write_all(b"abc").unwrap();
    assert_eq!(status(&all(&mut s)), 201);
    let r = send(
        f.port,
        b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\nExpect: foo\r\n\r\nabc",
    );
    assert_eq!(status(&r), 417, "{r}");
    assert!(r.ends_with("0\r\n\r\n"));
    // HTTP/1.0 ignores Expect.
    let r = send(
        f.port,
        b"POST /echo HTTP/1.0\r\nContent-Type: text/plain\r\nContent-Length: 3\r\nExpect: foo\r\n\r\nabc",
    );
    assert_eq!(status(&r), 201, "{r}");
}

#[test]
fn pipelined_requests_mixing_lengths_and_chunks_answer_in_order() {
    let f = start();
    let r = send(
        f.port,
        b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nContent-Length: 3\r\n\r\nabc\
POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n0\r\n\r\n\
POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\nzz\
GET /ok HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    let statuses: Vec<u16> = r
        .match_indices("HTTP/1.1 ")
        .map(|(i, _)| r[i + 9..i + 12].parse().unwrap())
        .collect();
    // The third has no content type: body-parser leaves it, no rule, 201.
    assert_eq!(statuses, vec![201, 201, 201, 200], "{r}");
}

#[test]
fn a_body_without_a_content_type_is_drained_whatever_its_size() {
    let f = start();
    let size = 11 * 1024 * 1024;
    let mut raw = format!(
        "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
    )
    .into_bytes();
    raw.extend(std::iter::repeat_n(b'z', size));
    assert_eq!(status(&send(f.port, &raw)), 201);
}

#[test]
fn inflated_bodies_are_held_to_the_limit() {
    use std::io::Write as _;
    let f = start();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&vec![b' '; 10 * 1024 * 1024 + 1]).unwrap();
    let packed = gz.finish().unwrap();
    let mut raw = format!(
        "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        packed.len()
    )
    .into_bytes();
    raw.extend_from_slice(&packed);
    let r = send(f.port, &raw);
    assert_eq!(status(&r), 413, "{}", &r[..r.len().min(300)]);
    assert!(r.contains("PayloadTooLargeError"));
}

#[test]
fn slow_heads_and_bodies_meet_nodes_deadlines() {
    let f = start_with(Timeouts {
        keep_alive: Duration::from_millis(200),
        headers: Duration::from_millis(300),
        request: Duration::from_millis(700),
    });
    let timeout = "HTTP/1.1 408 Request Timeout\r\nConnection: close\r\n\r\n";
    // A head trickling in, a byte at a time, still ends at the deadline.
    let mut s = connect(f.port);
    let start = Instant::now();
    s.write_all(b"GET /ok HTTP/1.1\r\nX-Slow: ").unwrap();
    let writer = {
        let mut w = s.try_clone().unwrap();
        std::thread::spawn(move || {
            for _ in 0..40 {
                if w.write_all(b"a").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        })
    };
    assert_eq!(all(&mut s), timeout);
    let took = start.elapsed();
    assert!(
        took >= Duration::from_millis(280)
            && took
                < crate::test_time::scaled_below(
                    Duration::from_millis(900),
                    Duration::from_millis(1500)
                ),
        "{took:?}"
    );
    writer.join().unwrap();
    // A body trickling in ends at the request deadline.
    let mut s = connect(f.port);
    let start = Instant::now();
    s.write_all(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nContent-Length: 100\r\n\r\n")
        .unwrap();
    let writer = {
        let mut w = s.try_clone().unwrap();
        std::thread::spawn(move || {
            for _ in 0..60 {
                if w.write_all(b"a").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        })
    };
    assert_eq!(all(&mut s), timeout);
    let took = start.elapsed();
    assert!(
        took >= Duration::from_millis(650)
            && took
                < crate::test_time::scaled_below(
                    Duration::from_millis(1400),
                    Duration::from_millis(1500)
                ),
        "{took:?}"
    );
    writer.join().unwrap();
    // An idle keep-alive connection closes quietly after its time.
    let mut s = connect(f.port);
    s.write_all(b"GET /ok HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let start = Instant::now();
    let r = all(&mut s);
    assert_eq!(status(&r), 200);
    assert!(r.ends_with("ok"));
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(1)));
}

#[test]
fn an_early_end_mid_head_is_a_400() {
    let f = start();
    let mut s = connect(f.port);
    s.write_all(b"GET /ok HTTP/1.1\r\nHost: x").unwrap();
    s.shutdown(Shutdown::Write).unwrap();
    assert_eq!(all(&mut s), BARE_400);
}

#[test]
fn a_1xx_answer_closes_the_connection_and_a_mock_date_is_the_only_date() {
    let f = start();
    let start = Instant::now();
    let r = send(f.port, b"GET /early HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 150 unknown\r\n"), "{r}");
    assert!(!r.contains("never sent"));
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(1)));
    let r = send(
        f.port,
        b"GET /dated HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(r.matches("Date: ").count(), 1, "{r}");
    assert!(r.contains("Date: Mon, 01 Jan 2001 00:00:00 GMT\r\n"));
}

#[test]
fn many_requests_on_one_connection_do_not_slow_down() {
    // Each head is parsed from where the last one ended.
    let f = start();
    let mut raw = Vec::new();
    for _ in 0..300 {
        raw.extend_from_slice(b"GET /ok HTTP/1.1\r\nHost: x\r\n\r\n");
    }
    raw.extend_from_slice(b"GET /ok HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    let start = Instant::now();
    let r = send(f.port, &raw);
    assert_eq!(r.matches("HTTP/1.1 200 OK").count(), 301);
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
}
