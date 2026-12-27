//! QA tests for batch B3 (response pane). Each expectation is what Bruno's
//! JavaScript does for the same input: `utils/common` (`formatSize`,
//! `formatDuration`, `getContentType`, `formatResponse`, `formatHexView`),
//! `utils/response`, `jsonpath-plus` 10, the XML preview's `xmlToObject`
//! over `DOMParser`, `linkify-it` in the text preview, `mime-types` 2.1 and
//! `content-disposition` 0.5 in Electron's "save response to file". A test
//! marked `#[ignore = "QA B3: ..."]` shows a mismatch or a defect that is
//! still open; its reason says which. One marked `#[ignore = "Accepted
//! difference: ..."]` is a JS behaviour the port deliberately does not copy.
use super::format::{self, Format, Preview};
use super::highlight::{spans, Lang, Tok};
use super::*;
use super::{jsonpath, tree, xml};
use serde_json::json;
use std::time::{Duration, Instant};

fn h(name: &str, value: &str) -> Vec<(String, String)> {
    vec![(name.into(), value.into())]
}

/// Fails when `f` takes longer than `limit` (debug build).
fn timed<T>(limit: Duration, what: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    let took = start.elapsed();
    let limit = crate::test_time::scaled(limit);
    assert!(took < limit, "{what} took {took:?} (limit {limit:?})");
    out
}

fn js_file(relative: &str) -> Option<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../packages/bruno-app/src")
        .join(relative);
    std::fs::read_to_string(path).ok()
}

// ---------------------------------------------------------------- badges

#[test]
fn every_status_phrase_matches_the_js_map() {
    let Some(source) = js_file("components/ResponsePane/StatusCode/get-status-code-phrase.js")
    else {
        return;
    };
    let mut seen = 0;
    for line in source.lines() {
        let line = line.trim();
        let Some((code, rest)) = line.split_once(": '") else {
            continue;
        };
        let Ok(code) = code.parse::<u16>() else {
            continue;
        };
        let phrase = rest
            .trim_end_matches(',')
            .trim_end_matches('\'')
            .replace("\\'", "'");
        assert_eq!(format::status_phrase(code), Some(phrase.as_str()), "{code}");
        seen += 1;
    }
    assert_eq!(seen, 63);
    // Codes outside the map have no phrase, as `statusCodePhraseMap[code]`.
    for code in [0, 199, 299, 419, 509, 599, 999] {
        assert_eq!(format::status_phrase(code), None);
        assert_eq!(format::status_text(code, false), code.to_string());
    }
    assert_eq!(
        format::status_text(503, true),
        "503 Service Unavailable - STREAMING"
    );
}

#[test]
fn status_colour_bands() {
    for (code, ok) in [
        (100, Some(true)),
        (299, Some(true)),
        (300, Some(false)),
        (499, Some(false)),
        (599, Some(false)),
        (600, None),
        (99, None),
    ] {
        assert_eq!(format::status_ok(code), ok, "{code}");
    }
}

#[test]
fn format_size_matches_js_away_from_ties() {
    // formatSize(bytes, 2) as ResponseSize calls it.
    for (bytes, js) in [
        (0, "0B"),
        (1, "1B"),
        (1023, "1023B"),
        (1024, "1.00KB"),
        (1025, "1.00KB"),
        (1536, "1.50KB"),
        (10_240, "10.00KB"),
        (1_048_575, "1024.00KB"),
        (1_048_576, "1.00MB"),
        (10 * 1024 * 1024 + 1, "10.00MB"),
        (1_073_741_823, "1024.00MB"),
        (1_073_741_824, "1.00GB"),
        (5_000_000_000_000, "4656.61GB"),
    ] {
        assert_eq!(format::format_size(bytes, 2), js, "{bytes}");
    }
    // formatSize(bytes) with the default precision 1 (large response warning).
    assert_eq!(format::format_size(10 * 1024 * 1024 + 1, 1), "10.0MB");
    assert_eq!(format::format_size(u64::MAX, 2), "17179869184.00GB");
}

#[test]
fn format_size_rounds_ties_like_to_fixed() {
    // 1152 / 1024 = 1.125 exactly; (1.125).toFixed(2) === "1.13".
    assert_eq!(format::format_size(1152, 2), "1.13KB");
    // 2.5 MB: (2.5).toFixed(0)-style tie at the second decimal: 2.625 -> "2.63".
    assert_eq!(format::format_size(2_752_512, 2), "2.63MB");
}

#[test]
fn format_duration_and_stopwatch_match_js_away_from_ties() {
    for (micros, js) in [
        (0, "0ms"),
        (400, "0ms"),
        (500, "1ms"),
        (12_400, "12ms"),
        (999_400, "999ms"),
        (999_500, "1.00s"),
        (1_000_000, "1.00s"),
        (1_234_000, "1.23s"),
        (61_000_000, "61.00s"),
        (3_600_000_000, "3600.00s"),
    ] {
        assert_eq!(
            format::format_duration(Duration::from_micros(micros)),
            js,
            "{micros}µs"
        );
    }
    for (ms, js) in [
        (0, "Loading..."),
        (249, "Loading..."),
        (300, "0.3s"),
        (1_000, "1.0s"),
        (1_260, "1.3s"),
        (1_750, "1.8s"),
        (59_940, "59.9s"),
    ] {
        assert_eq!(format::stopwatch(Duration::from_millis(ms)), js, "{ms}ms");
    }
}

#[test]
fn format_duration_and_stopwatch_round_ties_like_to_fixed() {
    assert_eq!(
        format::format_duration(Duration::from_millis(1_125)),
        "1.13s"
    );
    assert_eq!(format::stopwatch(Duration::from_millis(250)), "0.3s");
    assert_eq!(format::stopwatch(Duration::from_millis(1_250)), "1.3s");
    assert_eq!(format::stopwatch(Duration::from_millis(2_250)), "2.3s");
}

#[test]
fn size_tooltip_groups_digits_like_to_locale_string() {
    assert_eq!(format::group_digits(0), "0");
    assert_eq!(format::group_digits(12), "12");
    assert_eq!(format::group_digits(1_000), "1,000");
    assert_eq!(format::group_digits(100_000), "100,000");
    assert_eq!(format::group_digits(10_485_761), "10,485,761");
    assert_eq!(format::group_digits(u64::MAX), "18,446,744,073,709,551,615");
}

#[test]
fn error_message_strips_the_ipc_prefix() {
    let prefix = "Error invoking remote method 'send-http-request':";
    assert_eq!(
        format::error_message(&format!("{prefix} Error: connect ECONNREFUSED")),
        "Error: connect ECONNREFUSED"
    );
    // Nothing after the prefix: JS keeps the whole message.
    assert_eq!(format::error_message(prefix), prefix);
    assert_eq!(
        format::error_message(&format!("{prefix}   ")),
        format!("{prefix}   ")
    );
    assert_eq!(format::error_message("timeout"), "timeout");
}

// ------------------------------------------------- content type and formats

#[test]
fn get_content_type_normalises_like_js() {
    for (value, js) in [
        ("application/json", "application/ld+json"),
        ("application/json; charset=utf-8", "application/ld+json"),
        ("text/json", "application/ld+json"),
        ("application/problem+json", "application/ld+json"),
        ("application/x-ndjson", "application/x-ndjson"),
        ("application/json-seq", "application/ld+json"),
        ("application/JSON", "application/JSON"),
        ("Application/json", "application/ld+json"),
        (" application/json", " application/json"),
        ("application/vnd.api+json", "application/vnd.api+json"),
        ("application/a-b+c+json", "application/a-b+c+json"),
        ("IMAGE/SVG", "image/svg+xml"),
        ("image/svg+xml; charset=utf-8", "image/svg+xml"),
        ("text/xml", "application/xml"),
        ("application/soap+xml", "application/xml"),
        ("application/xhtml+xml", "application/xml"),
        ("application/XML", "application/XML"),
        ("text/javascript", "application/javascript"),
        ("TEXT/JAVASCRIPT", "application/javascript"),
        ("application/ecmascript", "application/javascript"),
        ("application/x-javascript", "application/x-javascript"),
        ("text/html", "text/html"),
        ("", ""),
    ] {
        assert_eq!(
            format::content_type(&h("Content-Type", value)),
            js,
            "{value:?}"
        );
    }
    assert_eq!(format::content_type(&h("x-content-type", "text/json")), "");
}

#[test]
fn default_response_format_matches_js_rules() {
    use Format::*;
    for (mime, js) in [
        ("text/html", (Html, true)),
        ("TEXT/HTML; charset=utf-8", (Html, true)),
        ("text/html ; charset=utf-8", (Raw, false)),
        ("application/json", (Json, false)),
        ("application/vnd.api+json", (Json, false)),
        ("application/+json", (Raw, false)),
        ("text/json", (Json, false)),
        ("text/x-foo+json", (Json, false)),
        ("application/jsonp", (Raw, false)),
        ("application/xml", (Xml, false)),
        ("text/xml", (Xml, false)),
        ("application/rss+xml", (Xml, false)),
        ("application/javascript", (JavaScript, false)),
        ("text/javascript", (JavaScript, false)),
        ("application/ecmascript", (Raw, false)),
        ("image/png", (Base64, true)),
        ("image/svg+xml", (Base64, true)),
        ("audio/mpeg", (Base64, true)),
        ("video/mp4", (Base64, true)),
        ("application/pdf", (Base64, true)),
        ("application/pdfx", (Raw, false)),
        ("text/plain", (Raw, false)),
        ("text/csv", (Raw, false)),
        ("application/octet-stream", (Raw, false)),
        ("", (Raw, false)),
        (";charset=utf-8", (Raw, false)),
    ] {
        assert_eq!(format::default_format(mime), js, "{mime:?}");
    }
}

#[test]
fn detection_follows_the_js_spec() {
    let repeat = |seq: &[u8], times: usize| seq.repeat(times);
    for text in [
        r#"{"a":"test"}"#,
        "{\n  \"a\": \"test\"\n}",
        r#"{"a":"测试"}"#,
        r#"{"code":0,"msg":"操作成功","data":{"name":"张三"}}"#,
        r#"{"message":"Привет, мир"}"#,
        r#"{"greeting":"こんにちは世界","mood":"😀🎉"}"#,
        "abc",
    ] {
        assert_eq!(
            format::detect(text.as_bytes()),
            Some("text/plain"),
            "{text}"
        );
    }
    let long = format!("{{\"a\":\"{}\"}}", "测".repeat(300));
    assert!(long.len() > 512 && (512 - 6) % 3 != 0);
    assert_eq!(format::detect(long.as_bytes()), Some("text/plain"));
    for seq in [
        &[0xE0, 0xA0, 0x80][..],
        &[0xED, 0x9F, 0xBF],
        &[0xF0, 0x90, 0x80, 0x80],
        &[0xF4, 0x8F, 0xBF, 0xBF],
    ] {
        assert_eq!(format::detect(&repeat(seq, 100)), Some("text/plain"));
    }
    assert_eq!(
        format::detect(br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#),
        Some("image/svg+xml")
    );
    assert_eq!(
        format::detect(
            b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"
        ),
        Some("image/svg+xml")
    );
    assert_eq!(format::detect(b"<!-- c --><svg/>"), Some("image/svg+xml"));
    // `<html>` does not take the slow path.
    assert_eq!(format::detect(b"<html><svg/></html>"), Some("text/plain"));
    assert_eq!(
        format::detect(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
        Some("image/png")
    );
    assert_eq!(format::detect(b"%PDF-1.7\n"), Some("application/pdf"));
    assert_eq!(
        format::detect(&[0x1F, 0x8B, 0x08, 0, 0, 0]),
        Some("application/gzip")
    );
    for bytes in [
        repeat(&[0x80, 0x81, 0xFE, 0xFF, 0x00], 100),
        repeat(&[0xE6, 0x61], 256),
        repeat(&[0xE0, 0x80, 0x80], 100),
        repeat(&[0xF0, 0x80, 0x80, 0x80], 100),
        repeat(&[0xED, 0xA0, 0x80], 100),
        repeat(&[0xF4, 0x90, 0x80, 0x80], 100),
        ["测试".as_bytes(), &[0u8; 200]].concat(),
        Vec::new(),
    ] {
        assert_eq!(format::detect(&bytes), None);
    }
}

#[test]
fn magic_numbers_match_js_and_short_buffers_never_match() {
    let cases: [(&[u8], Option<&str>); 22] = [
        (&[0xFF, 0xD8, 0xFF, 0xE0], Some("image/jpeg")),
        (b"GIF89a", Some("image/gif")),
        (b"RIFF\0\0\0\0WEBPVP8 ", Some("image/webp")),
        (b"\0\0\0\x1cftypavif", Some("image/avif")),
        (b"BM\0\0", Some("image/bmp")),
        (&[0x49, 0x49, 0x2A, 0], Some("image/tiff")),
        (&[0x4D, 0x4D, 0, 0x2A], Some("image/tiff")),
        (&[0, 0, 1, 0, 1, 0], Some("image/x-icon")),
        (b"<svg xmlns='x'/>", Some("image/svg+xml")),
        (b"\0\0\0\x18ftypmp42", Some("video/mp4")),
        (b"\0\0\0\x20ftypisom", Some("video/mp4")),
        (&[0x1A, 0x45, 0xDF, 0xA3], Some("video/webm")),
        (b"RIFF\0\0\0\0AVI LIST", Some("video/x-msvideo")),
        (&[0xFF, 0xFB, 0x90, 0x00], Some("audio/mpeg")),
        (b"RIFF\0\0\0\0WAVEfmt ", Some("audio/wav")),
        (b"OggS\0\x02", Some("audio/ogg")),
        (b"\0\0\0\x1cftypM4A ", Some("audio/m4a")),
        (b"PK\x03\x04", Some("application/zip")),
        (b"PK\x05\x06", Some("application/zip")),
        (b"PK\x01\x02", None),
        // `<svg` without the space is not a magic match (the slow path finds it).
        (b"<svg>", None),
        // Three bytes are below the four JS needs.
        (&[0xFF, 0xD8, 0xFF], None),
    ];
    for (bytes, expected) in cases {
        assert_eq!(format::magic_type(bytes), expected, "{bytes:?}");
    }
    // A short buffer padded with zeros must not match a zero pattern.
    assert_eq!(format::magic_type(b"\0\0\0\x18"), None);
    assert_eq!(format::magic_type(b"RIFF"), None);
}

#[test]
fn svg_scan_stays_inside_the_512_byte_sample() {
    let mut body = b"<?xml version=\"1.0\"?>".to_vec();
    body.resize(510, b' ');
    body.extend_from_slice(b"<svg xmlns='x'></svg>");
    // JS: textHead is 512 bytes, limit = min(512, 512 - 3) = 509, so the tag
    // starting at 510 is never seen and the body is plain text.
    assert_eq!(format::detect(&body), Some("text/plain"));
}

#[test]
fn format_options_follow_use_response_preview_format_options() {
    let all = 7;
    let bytes = 3;
    let png = [0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    for (raw, ct, n) in [
        (&png[..], "text/plain", bytes),
        (&b"%PDF-1.4"[..], "", bytes),
        (&b"PK\x03\x04rest"[..], "", bytes),
        (&[0u8; 64][..], "application/zip", bytes),
        (&[0u8; 64][..], "video/mp4", bytes),
        (&[0u8; 64][..], "IMAGE/PNG", all),
        (&[0u8; 64][..], "image/svg+xml", all),
        (&[0u8; 64][..], "", all),
        (&b"{}"[..], "image/png", all),
        (&b"<svg width='1'/>"[..], "image/svg+xml", all),
        (&b""[..], "audio/ogg", bytes),
    ] {
        assert_eq!(
            format::options(raw, &h("content-type", ct)).len(),
            n,
            "{ct}"
        );
    }
    assert_eq!(format::options(&png, &[]), &Format::BYTES);
}

#[test]
fn preview_mode_matches_query_result() {
    use Preview::*;
    assert_eq!(format::preview_mode(Format::Html, None), Web);
    assert_eq!(format::preview_mode(Format::JavaScript, None), Web);
    assert_eq!(format::preview_mode(Format::Json, Some("image/png")), Json);
    assert_eq!(format::preview_mode(Format::Xml, None), Xml);
    assert_eq!(format::preview_mode(Format::Raw, Some("image/png")), Text);
    for format in [Format::Hex, Format::Base64] {
        assert_eq!(format::preview_mode(format, Some("image/svg+xml")), Image);
        assert_eq!(format::preview_mode(format, Some("application/pdf")), Pdf);
        assert_eq!(format::preview_mode(format, Some("audio/wav")), Audio);
        assert_eq!(format::preview_mode(format, Some("video/webm")), Video);
        assert_eq!(format::preview_mode(format, Some("application/zip")), Text);
        assert_eq!(format::preview_mode(format, None), Text);
    }
}

#[test]
fn initial_format_needs_a_detected_body() {
    assert_eq!(
        format::initial_format(b"<p>hi</p>", &h("content-type", "text/html")),
        (Format::Html, true)
    );
    assert_eq!(
        format::initial_format(b"x", &h("content-type", "application/hal+json")),
        (Format::Json, false)
    );
    // getContentType turns text/xml into application/xml first.
    assert_eq!(
        format::initial_format(b"<a/>", &h("content-type", "text/xml")),
        (Format::Xml, false)
    );
    assert_eq!(format::initial_format(b"plain", &[]), (Format::Raw, false));
    let png = [0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    assert_eq!(
        format::initial_format(&png, &h("content-type", "image/png")),
        (Format::Base64, true)
    );
    assert_eq!(
        format::initial_format(&[0xFE; 100], &h("content-type", "image/png")),
        (Format::Raw, false)
    );
}

// ------------------------------------------------------------ hex and base64

#[test]
fn hex_view_matches_format_hex_view() {
    assert_eq!(format::hex_view(b""), "");
    assert_eq!(
        format::hex_view(b"0123456789abcdef"),
        "00000000: 30 31 32 33 34 35 36 37 38 39 61 62 63 64 65 66  0123456789abcdef\n"
    );
    let bytes: Vec<u8> = (0..=255).collect();
    let out = format::hex_view(&bytes);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 16);
    assert_eq!(
        lines[1],
        "00000010: 10 11 12 13 14 15 16 17 18 19 1A 1B 1C 1D 1E 1F  ................"
    );
    assert_eq!(
        lines[7],
        "00000070: 70 71 72 73 74 75 76 77 78 79 7A 7B 7C 7D 7E 7F  pqrstuvwxyz{|}~."
    );
    assert_eq!(lines[15].len(), 10 + 48 + 1 + 16);
    assert_eq!(&lines[15][..10], "000000f0: ");
    // Multi-byte UTF-8 shows as dots, one per byte.
    assert!(format::hex_view("é".as_bytes()).ends_with(" ..\n"));
}

#[test]
fn base64_and_raw_render_bytes_as_js() {
    assert_eq!(render(b"", Format::Base64, "").0, "");
    assert_eq!(render(b"\xff\xfe\x00", Format::Base64, "").0, "//4A");
    assert_eq!(render(b"ab", Format::Base64, "").0, "YWI=");
    // Buffer#toString replaces invalid UTF-8 with U+FFFD per maximal subpart.
    assert_eq!(
        render(b"a\xffb\xe6\x88c", Format::Raw, "").0,
        "a\u{FFFD}b\u{FFFD}c"
    );
    assert_eq!(render(b"", Format::Raw, "").0, "");
}

// --------------------------------------------------------- JSON formatting

#[test]
fn json_editor_text_matches_fast_json_format() {
    let cases = [
        ("{}", "{}"),
        ("[]", "[]"),
        (r#"{"a":{},"b":[]}"#, "{\n  \"a\": {},\n  \"b\": []\n}"),
        (
            "[1,[2,[3]]]",
            "[\n  1,\n  [\n    2,\n    [\n      3\n    ]\n  ]\n]",
        ),
        (
            "  {\n\t\"a\" :  1 ,\"b\":\"x y\"}  ",
            "{\n  \"a\": 1,\n  \"b\": \"x y\"\n}",
        ),
        (
            r#"{"s":"a\"b\\","t":"{[,:]}"}"#,
            "{\n  \"s\": \"a\\\"b\\\\\",\n  \"t\": \"{[,:]}\"\n}",
        ),
        (
            r#"{"data":1736184243098437392}"#,
            "{\n  \"data\": 1736184243098437392\n}",
        ),
        (r#"{"u":"测试😀"}"#, "{\n  \"u\": \"测试😀\"\n}"),
    ];
    for (raw, js) in cases {
        assert_eq!(render(raw.as_bytes(), Format::Json, "").0, js, "{raw}");
        assert_eq!(indent_json(raw).as_deref(), Some(js), "{raw}");
    }
    // A JSON scalar or a broken document is shown as it came.
    for raw in ["123", "\"str\"", "null", "{broken", "[1,]", ""] {
        assert_eq!(render(raw.as_bytes(), Format::Json, "").0, raw);
    }
}

#[test]
#[ignore = "Accepted difference: serde_json's 128-level recursion limit; JSON nested deeper is shown as it came (no indent, filter or tree) rather than risk the stack"]
fn deeply_nested_json_is_still_indented_and_previewed() {
    let depth = 200;
    let raw = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    assert!(indent_json(&raw).is_some());
    assert!(serde_json::from_str::<Value>(&raw).is_ok());
}

#[test]
fn very_deep_json_does_not_overflow_the_stack() {
    // 100k levels: the formatter must give up or format, never crash.
    let depth = 100_000;
    let raw = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    let _ = indent_json(&raw);
    let _ = jsonpath::filtered(raw.as_bytes(), "$..*");
    let _ = copy_text(raw.as_bytes(), Format::Json, true);
}

#[test]
fn ten_mib_json_formats_quickly() {
    let row = r#"{"name":"Bruno","latency":123,"tags":["a","b"],"ok":true},"#;
    let raw = format!("[{}null]", row.repeat(10 * 1024 * 1024 / row.len()));
    let out = timed(Duration::from_secs(6), "indent_json 10 MiB", || {
        indent_json(&raw).unwrap()
    });
    assert!(out.starts_with("[\n  {\n    \"name\": \"Bruno\","));
    let body = timed(Duration::from_secs(6), "Body::text 10 MiB", || {
        Body::text(out, Lang::Json)
    });
    assert!(body.offsets.len() > 1_000_000);
}

#[test]
fn binary_and_empty_bodies_render_in_every_format() {
    let bodies: [&[u8]; 5] = [
        b"",
        b"\xff\xfe\xfd",
        &[0u8; 300],
        "\u{FEFF}{\"a\":1}".as_bytes(),
        b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
    ];
    let formats = [
        Format::Json,
        Format::Html,
        Format::Xml,
        Format::JavaScript,
        Format::Raw,
        Format::Hex,
        Format::Base64,
    ];
    for raw in bodies {
        for format in formats {
            let (text, _) = render(raw, format, "$..a");
            if raw.is_empty() {
                assert!(text.is_empty(), "{format:?}");
            }
            let body = Body::text(text, Lang::Plain);
            for i in 0..body.offsets.len() {
                let _ = body.line(i);
            }
        }
        let _ = copy_text(raw, Format::Raw, true);
        let _ = Body::new(raw);
    }
}

#[test]
fn copy_in_preview_is_json_stringify_with_two_spaces() {
    assert_eq!(
        copy_text(br#"{"a":[1,{"b":null}]}"#, Format::Hex, true),
        "{\n  \"a\": [\n    1,\n    {\n      \"b\": null\n    }\n  ]\n}"
    );
    assert_eq!(copy_text(b"[]", Format::Raw, true), "[]");
    assert_eq!(copy_text(b"{}", Format::Raw, true), "{}");
    assert_eq!(copy_text(b"not json", Format::Json, true), "not json");
    // In the editor, the selected format's text.
    assert_eq!(copy_text(b"hi", Format::Base64, false), "aGk=");
}

#[test]
fn html_preview_base_matches_escape_html() {
    assert_eq!(
        html_document(b"<head><title>t</title></head><head>", "https://x.test/?a=\"<'>&"),
        "<head><base href=\"https://x.test/?a=&quot;&lt;&#039;&gt;&amp;\"><title>t</title></head><head>"
    );
    // `<HEAD>` is not `<head>`: JS's includes is case-sensitive too.
    assert_eq!(
        html_document(b"<HEAD></HEAD>", ""),
        "<head><base href=\"\"></head><HEAD></HEAD>"
    );
}

// -------------------------------------------------------------- JSONPath

fn store() -> Value {
    json!({"store": {
        "book": [
            {"category": "reference", "author": "Nigel Rees", "title": "Sayings", "price": 8.95},
            {"category": "fiction", "author": "Evelyn Waugh", "title": "Sword", "price": 12.99},
            {"category": "fiction", "author": "Herman Melville", "title": "Moby Dick", "isbn": "0-553", "price": 8.99},
            {"category": "fiction", "author": "J. R. R. Tolkien", "title": "Rings", "isbn": "0-395", "price": 22.99}
        ],
        "bicycle": {"color": "red", "price": 19.95}
    }})
}

fn q(value: &Value, path: &str) -> Value {
    Value::Array(jsonpath::query(value, path).unwrap_or_else(|e| panic!("{path}: {e}")))
}

#[test]
fn jsonpath_plus_readme_examples() {
    let s = store();
    let titles = |path: &str| -> Vec<String> {
        jsonpath::query(&s, path)
            .unwrap()
            .into_iter()
            .map(|v| v["title"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(q(&s, "$.store.book[*].author").as_array().unwrap().len(), 4);
    assert_eq!(q(&s, "$..author").as_array().unwrap().len(), 4);
    assert_eq!(q(&s, "$.store.*").as_array().unwrap().len(), 2);
    assert_eq!(
        q(&s, "$.store..price"),
        json!([8.95, 12.99, 8.99, 22.99, 19.95])
    );
    assert_eq!(titles("$..book[2]"), ["Moby Dick"]);
    assert_eq!(titles("$..book[-1:]"), ["Rings"]);
    assert_eq!(titles("$..book[0,1]"), ["Sayings", "Sword"]);
    assert_eq!(titles("$..book[:2]"), ["Sayings", "Sword"]);
    assert_eq!(titles("$..book[?(@.isbn)]"), ["Moby Dick", "Rings"]);
    assert_eq!(titles("$..book[?(@.price<10)]"), ["Sayings", "Moby Dick"]);
    assert_eq!(q(&s, "$..*").as_array().unwrap().len(), 27);
    // Relative paths and bare bracket words.
    assert_eq!(q(&s, "store.bicycle.color"), json!(["red"]));
    assert_eq!(q(&s, "$.store[bicycle].color"), json!(["red"]));
    assert_eq!(q(&s, "$[\"store\"]['bicycle'][\"color\"]"), json!(["red"]));
}

#[test]
fn jsonpath_descent_order_is_jsonpath_plus_order() {
    // jsonpath-plus applies the rest of the path at a node, then descends
    // into its children: `$..*` lists all of a level before going deeper.
    let v = json!({"a": {"x": 1, "y": {"z": 2}}, "b": [3, {"w": 4}]});
    assert_eq!(
        q(&v, "$..*"),
        json!([
            {"x": 1, "y": {"z": 2}},
            [3, {"w": 4}],
            1,
            {"z": 2},
            2,
            3,
            {"w": 4},
            4
        ])
    );
    assert_eq!(q(&v, "$..z"), json!([2]));
    assert_eq!(q(&v, "$..[0]"), json!([3]));
    // Descent goes through null and scalars without matching them.
    assert_eq!(q(&json!([null, 1, "s", {"k": 1}]), "$..k"), json!([1]));
}

#[test]
fn jsonpath_names_with_special_characters() {
    let v = json!({"a.b": 1, "a-b": 2, "a b": 3, "日本": 4, "": 5, "0": 6, "$": 7});
    assert_eq!(q(&v, "$['a.b']"), json!([1]));
    assert_eq!(q(&v, "$.a-b"), json!([2]));
    assert_eq!(q(&v, "$['a b']"), json!([3]));
    assert_eq!(q(&v, "$.日本"), json!([4]));
    assert_eq!(q(&v, "$['日本']"), json!([4]));
    assert_eq!(q(&v, "$.0"), json!([6]));
    assert_eq!(q(&v, "$[0]"), json!([6]));
}

#[test]
fn jsonpath_filters() {
    let v = json!([
        {"n": 1, "s": "a", "b": true, "t": [1, 2]},
        {"n": 2, "s": "b", "b": false, "t": []},
        {"n": 3, "s": "", "b": null},
        {"n": 0}
    ]);
    let ns = |path: &str| {
        q(&v, path)
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["n"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ns("$[?(@.n > 1)]"), [json!(2), json!(3)]);
    assert_eq!(ns("$[?(@.n >= 1 && @.n <= 2)]"), [json!(1), json!(2)]);
    assert_eq!(ns("$[?(@.n === 0 || @.s === 'b')]"), [json!(2), json!(0)]);
    assert_eq!(ns("$[?(@.n != 1)]"), [json!(2), json!(3), json!(0)]);
    assert_eq!(ns("$[?(@.s)]"), [json!(1), json!(2)]);
    assert_eq!(ns("$[?(!@.s)]"), [json!(3), json!(0)]);
    assert_eq!(ns("$[?(@.b)]"), [json!(1)]);
    assert_eq!(ns("$[?(@.b === false)]"), [json!(2)]);
    assert_eq!(ns("$[?(@.b === null)]"), [json!(3)]);
    assert_eq!(ns("$[?(@.t.length > 1)]"), [json!(1)]);
    assert_eq!(ns("$[?(@.s.length == 0)]"), [json!(3)]);
    assert_eq!(ns("$[?((@.n == 1 || @.n == 2) && @.b)]"), [json!(1)]);
    // `undefined` compares false either way.
    assert_eq!(ns("$[?(@.missing < 1)]"), Vec::<Value>::new());
    assert_eq!(ns("$[?(@.missing > 1)]"), Vec::<Value>::new());
    // `@` alone is the item.
    assert_eq!(q(&json!([1, 5, 10]), "$[?(@ > 4)]"), json!([5, 10]));
    // Filters run over object values too.
    assert_eq!(
        q(&json!({"a": {"k": 1}, "b": {"k": 2}}), "$[?(@.k == 2)]"),
        json!([{"k": 2}])
    );
    // A filter on a scalar finds nothing.
    assert_eq!(q(&json!({"a": 1}), "$.a[?(@)]"), json!([]));
}

#[test]
fn jsonpath_slices_like_jsonpath_plus() {
    let v = json!([0, 1, 2, 3, 4, 5]);
    assert_eq!(q(&v, "$[1:3]"), json!([1, 2]));
    assert_eq!(q(&v, "$[-2:]"), json!([4, 5]));
    assert_eq!(q(&v, "$[:-4]"), json!([0, 1]));
    assert_eq!(q(&v, "$[::2]"), json!([0, 2, 4]));
    assert_eq!(q(&v, "$[1::3]"), json!([1, 4]));
    assert_eq!(q(&v, "$[::0]"), json!([0, 1, 2, 3, 4, 5]));
    assert_eq!(q(&v, "$[-100:100]"), json!([0, 1, 2, 3, 4, 5]));
    assert_eq!(q(&v, "$[4:2]"), json!([]));
    // A negative step is not a slice in jsonpath-plus: no match.
    assert_eq!(q(&v, "$[::-1]"), json!([]));
    // Slices apply to arrays only.
    assert_eq!(q(&json!({"a": 1}), "$[0:1]"), json!([]));
}

#[test]
fn jsonpath_zero_slice_end_means_length() {
    let v = json!([0, 1, 2]);
    assert_eq!(q(&v, "$[0:0]"), json!([0, 1, 2]));
    assert_eq!(q(&v, "$[1:0]"), json!([1, 2]));
}

#[test]
fn jsonpath_huge_slice_step_does_not_panic() {
    let v = json!([0, 1, 2, 3]);
    let result = std::panic::catch_unwind(|| q(&v, "$[1:3:9223372036854775807]"));
    // JS: parseInt gives 9223372036854776000, so the slice yields one item.
    assert_eq!(result.ok(), Some(json!([1])));
}

#[test]
fn jsonpath_negative_index_finds_nothing() {
    assert_eq!(q(&store(), "$.store.book[-1].title"), json!([]));
}

#[test]
#[ignore = "Accepted difference: '.length' and string indexing are only supported inside ?() filters, the form Bruno's filter box is used with"]
fn jsonpath_length_and_string_index_outside_filters() {
    assert_eq!(q(&store(), "$.store.book.length"), json!([4]));
    assert_eq!(q(&json!({"s": "abc"}), "$.s.length"), json!([3]));
    assert_eq!(q(&json!({"s": "abc"}), "$.s[0]"), json!(["a"]));
}

#[test]
#[ignore = "Accepted difference: '==' / '!=' compare strictly (as ===); JS loose-equality coercion is not reproduced"]
fn jsonpath_double_equals_is_loose() {
    let v = json!([{"id": "1"}, {"id": 2}, {"id": 1}]);
    assert_eq!(q(&v, "$[?(@.id == 1)]"), json!([{"id": "1"}, {"id": 1}]));
    assert_eq!(q(&v, "$[?(@.id === 1)]"), json!([{"id": 1}]));
    assert_eq!(q(&v, "$[?(@.id != '2')]"), json!([{"id": "1"}, {"id": 1}]));
}

#[test]
fn filtered_output_is_json_stringify_of_the_matches() {
    let raw = serde_json::to_vec(&store()).unwrap();
    assert_eq!(
        jsonpath::filtered(&raw, "$..bicycle").unwrap(),
        "[\n  {\n    \"color\": \"red\",\n    \"price\": 19.95\n  }\n]"
    );
    assert_eq!(jsonpath::filtered(&raw, "$.nothing").unwrap(), "[]");
    assert_eq!(
        jsonpath::filtered(br#"{"s":"\u00e9\n"}"#, "$.s").unwrap(),
        "[\n  \"é\\n\"\n]"
    );
    // The editor ignores a blank filter (JS: '' is falsy).
    assert_eq!(
        render(br#"{"a":1}"#, Format::Json, "").0,
        "{\n  \"a\": 1\n}"
    );
}

#[test]
fn filtered_numbers_print_like_json_stringify() {
    assert_eq!(
        jsonpath::filtered(br#"{"a":10.0,"b":1e21,"c":2.50}"#, "$.*").unwrap(),
        "[\n  10,\n  1e+21,\n  2.5\n]"
    );
}

#[test]
fn filtered_objects_order_integer_keys_first() {
    assert_eq!(
        jsonpath::filtered(br#"{"b":1,"2":2,"1":3}"#, "$.*").unwrap(),
        "[\n  3,\n  2,\n  1\n]"
    );
}

#[test]
fn malformed_paths_never_panic() {
    let s = store();
    for path in [
        "$[",
        "$]",
        "$.",
        "$..",
        "$[?(",
        "$[?(@.a ==",
        "$[?(@.a == 'x)]",
        "$['a",
        "$[\"",
        "$[1:2:3:4]",
        "$[,]",
        "$[ ]",
        "$.a[",
        "$..[",
        "$[?()]",
        "$[?(@.a &&)]",
        "@",
        "$$",
        "$.é[",
        "$[é]",
        "$[?(@.é == 'ü')]",
        "$[-]",
        "$[99999999999999999999]",
        "$[-9223372036854775808]",
        "$[:-9223372036854775808]",
        "\u{0}",
        "$[?(!!!!@.a)]",
        "$[?(((@.price)))]",
        " $.store ",
        "$.store\n.book",
    ] {
        let _ = jsonpath::query(&s, path);
        let _ = jsonpath::filtered(b"{\"a\":[1]}", path);
    }
}

#[test]
fn jsonpath_over_ten_mib_is_fast_enough() {
    let row = r#"{"id":1,"name":"n","tags":["x","y"],"nested":{"price":3.5}},"#;
    let raw = format!("[{}{{}}]", row.repeat(10 * 1024 * 1024 / row.len()));
    // Parse, query and print on each filter change (the body is re-parsed
    // every time). Debug builds get twice the budget.
    let budget = Duration::from_secs(if cfg!(debug_assertions) { 10 } else { 4 });
    let out = timed(budget, "filter 10 MiB", || {
        jsonpath::filtered(raw.as_bytes(), "$[?(@.nested.price > 3)].nested").unwrap()
    });
    assert!(out.starts_with("[\n  {\n    \"price\": 3.5"));
}

// ------------------------------------------------------------------- XML

fn xml_tree(src: &str) -> Result<(String, Value), &'static str> {
    xml::tree(src)
}

const PARSE_ERROR: &str = "Failed to parse XML string. Invalid XML format.";

#[test]
fn xml_to_object_matches_the_js_preview() {
    let cases = [
        (
            r#"<error xmlns="http://docs.oasis-open.org/odata/ns/metadata">
                <code>Unauthorized</code>
                <message>The credentials provided are incorrect</message>
            </error>"#,
            "error",
            json!({
                "_xmlns": "http://docs.oasis-open.org/odata/ns/metadata",
                "code": "Unauthorized",
                "message": "The credentials provided are incorrect"
            }),
        ),
        (
            "<response><status>ok</status><error>none</error></response>",
            "response",
            json!({"status": "ok", "error": "none"}),
        ),
        (
            "<error>Something went wrong</error>",
            "error",
            json!("Something went wrong"),
        ),
        (
            "<user><name>Bob</name><age>42</age></user>",
            "user",
            json!({"name": "Bob", "age": "42"}),
        ),
        // Text next to elements is dropped.
        ("<r>t<b>1</b>u</r>", "r", json!({"b": "1"})),
        // Text split by a comment joins with a space.
        ("<r>a<!--c-->b</r>", "r", json!("a b")),
        ("<r>  a  \n  </r>", "r", json!("a")),
        // Attributes with text.
        (
            r#"<r><b k="v" e="">t</b></r>"#,
            "r",
            json!({"b": {"_k": "v", "_e": "", "_text": "t"}}),
        ),
        // Empty elements vanish unless the name repeats (lower-case compare).
        (
            "<r><a/><a/><b>1</b></r>",
            "r",
            json!({"a": [null, null], "b": "1"}),
        ),
        ("<r><A/><A/><b>1</b></r>", "r", json!({"b": "1"})),
        ("<r><a>1</a><b/><a>2</a></r>", "r", json!({"a": ["1", "2"]})),
        // Namespaces keep their prefixes.
        (
            r#"<ns:r xmlns:ns="u"><ns:b>1</ns:b></ns:r>"#,
            "ns:r",
            json!({"_xmlns:ns": "u", "ns:b": "1"}),
        ),
        // Entities and character references decode.
        (
            "<r a=\"&lt;&amp;&#x41;&#66;\">&quot;&apos;&gt;</r>",
            "r",
            json!({"_a": "<&AB", "_text": "\"'>"}),
        ),
        // Prolog, doctype and comments around the root.
        (
            "<?xml version=\"1.0\"?>\n<!DOCTYPE r>\n<!-- c -->\n<r><x>1</x></r>\n<!-- end -->",
            "r",
            json!({"x": "1"}),
        ),
        // '>' inside an attribute value.
        (
            r#"<r a="1>2"><x>y</x></r>"#,
            "r",
            json!({"_a": "1>2", "x": "y"}),
        ),
    ];
    for (src, name, value) in cases {
        assert_eq!(xml_tree(src), Ok((name.to_owned(), value)), "{src}");
    }
    for bad in [
        "",
        "this is not xml at all",
        "<user><name>Bob</name>",
        "<a><b></a></b>",
        "<a></b>",
        "<a/><b/>",
        "text<a/>",
        "<a/>text",
        "<a x=1></a>",
        "<a x></a>",
        "<a x=\"1></a>",
        "<a><!-- open</a>",
        "< a></a>",
        "<a><![CDATA[x</a>",
    ] {
        assert_eq!(xml_tree(bad), Err(PARSE_ERROR), "{bad:?}");
    }
}

#[test]
fn empty_root_shows_the_parse_error() {
    for src in ["<a/>", "<a></a>", "<a> </a>", "<r><A/><A/></r>"] {
        assert_eq!(xml_tree(src), Err(PARSE_ERROR), "{src}");
    }
}

#[test]
fn cdata_content_is_dropped_like_js() {
    assert_eq!(
        xml_tree("<r><a><![CDATA[x]]></a><b>y</b></r>"),
        Ok(("r".to_owned(), json!({"b": "y"})))
    );
}

#[test]
#[ignore = "Accepted difference: the XML reader is lenient (undefined entities, bare '&', '<' in attributes, duplicate attributes) where DOMParser is strict"]
fn not_well_formed_xml_shows_the_parse_error() {
    for src in [
        "<a>&nbsp;</a>",
        "<a>x & y</a>",
        "<a b=\"<\"><c/></a>",
        "<a b=\"1\" b=\"2\"><c/></a>",
        "<a><b>1</b><b>2</a>",
    ] {
        assert_eq!(xml_tree(src), Err(PARSE_ERROR), "{src}");
    }
}

#[test]
fn xml_formatter_layout() {
    assert_eq!(xml::format("", false).as_deref(), Some(""));
    assert_eq!(
        xml::format("<a><b><c>1</c></b></a>", false).unwrap(),
        "<a>\n    <b>\n        <c>1</c>\n    </b>\n</a>"
    );
    // collapseContent keeps a text-only element on one line, trimmed.
    assert_eq!(xml::format("<a>\n   x  \n</a>", false).unwrap(), "<a>x</a>");
    // HTML gets a space before '/>' (whiteSpaceAtEndOfSelfClosingTag).
    assert_eq!(
        xml::format("<p><img src='a'/><br /></p>", true).unwrap(),
        "<p>\n    <img src='a' />\n    <br />\n</p>"
    );
    assert_eq!(
        xml::format("<p><img src='a'/></p>", false).unwrap(),
        "<p>\n    <img src='a'/>\n</p>"
    );
    // Not nesting: shown as it came.
    assert_eq!(render(b"<a><b></a>", Format::Xml, "").0, "<a><b></a>");
    assert_eq!(render(b"plain text", Format::Xml, "").0, "plain text");
}

#[test]
fn xml_never_panics_on_odd_input() {
    for src in [
        "<",
        ">",
        "<>",
        "</>",
        "<a",
        "<a/",
        "</a",
        "<!",
        "<!-",
        "<!--",
        "<?",
        "<?x",
        "<![CDATA[",
        "<a b='>",
        "<a b=\"x\" c='y' />",
        "<é ü=\"ö\">ß</é>",
        "<a>&#xFFFFFFFF;</a>",
        "<a>&#;</a>",
        "<a>&;</a>",
        "<a>&#x;</a>",
        "<a>&#55296;</a>",
        "<a>&</a>",
        "<a>\u{0}</a>",
        "<a\u{3000}b='1'/>",
        "<a b='1'c='2'/>",
        "<a =\"1\"/>",
    ] {
        let _ = xml::tree(src);
        let _ = xml::format(src, false);
        let _ = xml::format(src, true);
        let _ = render(src.as_bytes(), Format::Html, "");
    }
}

#[test]
fn many_xml_siblings_build_the_tree_quickly() {
    let src = format!("<r>{}</r>", "<item>x</item>".repeat(20_000));
    let (_, value) = timed(Duration::from_secs(2), "xml tree of 20k siblings", || {
        xml::tree(&src).unwrap()
    });
    assert_eq!(value["item"].as_array().unwrap().len(), 20_000);
}

#[test]
fn ten_mib_xml_formats_quickly() {
    let row = "<item id=\"1\"><name>Bruno</name><tags><t>a</t><t>b</t></tags></item>";
    let src = format!("<r>{}</r>", row.repeat(10 * 1024 * 1024 / row.len()));
    let out = timed(Duration::from_secs(6), "xml::format 10 MiB", || {
        xml::format(&src, false).unwrap()
    });
    assert!(out.starts_with("<r>\n    <item id=\"1\">\n        <name>Bruno</name>"));
}

#[test]
fn deep_xml_formats_without_recursion() {
    // 2,000 levels: indentation grows quadratically (16 MB here) but the
    // formatter itself is iterative.
    let depth = 2_000;
    let src = format!("{}x{}", "<a>".repeat(depth), "</a>".repeat(depth));
    assert!(xml::format(&src, false).is_some());
}

#[test]
fn deeply_nested_xml_format_is_capped() {
    let depth = 50_000;
    let src = format!("{}x{}", "<a>".repeat(depth), "</a>".repeat(depth));
    let out = xml::format(&src, false);
    assert!(out.is_none_or(|text| text.len() <= 64 * 1024 * 1024));
}

#[test]
fn deep_xml_tree_does_not_abort() {
    // Run on an 8 MiB thread, the size of the main thread the preview runs on.
    let depth: usize = std::env::var("QA_XML_DEPTH")
        .ok()
        .and_then(|d| d.parse().ok())
        .unwrap_or(50_000);
    let src = format!("{}x{}", "<a>".repeat(depth), "</a>".repeat(depth));
    let handle = std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let _ = xml::tree(&src);
        })
        .unwrap();
    handle.join().unwrap();
}

// ------------------------------------------------------------- tree rows

#[test]
fn json_tree_rows_are_lazy_and_pointer_escaped() {
    let big: Vec<Value> = (0..100_000).map(|i| json!({"i": i, "list": [i]})).collect();
    let root = json!({"a~b": {"c/d": 1}, "big": big, "empty": {}, "none": []});
    let rows = timed(Duration::from_millis(200), "json_rows folded", || {
        tree::json_rows(&root, &tree::Toggles::new())
    });
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[1].pointer, "/a~0b");
    assert_eq!(
        rows[2].kind,
        tree::Kind::Branch {
            open: false,
            array: true,
            len: 100_000
        }
    );
    // Empty branches still show as folded branches with 0 entries.
    assert_eq!(
        rows[3].kind,
        tree::Kind::Branch {
            open: false,
            array: false,
            len: 0
        }
    );
    let mut toggles = tree::Toggles::new();
    toggles.insert("/a~0b".into(), true);
    let rows = tree::json_rows(&root, &toggles);
    assert_eq!(rows[2].pointer, "/a~0b/c~1d");
    assert_eq!(root.pointer(&rows[2].pointer), Some(&json!(1)));
    // Opening the big array lists its 100k items, each folded.
    toggles.insert("/big".into(), true);
    let rows = timed(Duration::from_secs(2), "json_rows 100k open", || {
        tree::json_rows(&root, &toggles)
    });
    assert_eq!(rows.len(), 6 + 2 + 100_000 + 1);
    // Every pointer resolves.
    for row in &rows {
        assert!(root.pointer(&row.pointer).is_some(), "{}", row.pointer);
    }
    // An array root is open too.
    let rows = tree::json_rows(&json!([1, [2]]), &tree::Toggles::new());
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[2].pointer, "/1");
}

#[test]
fn xml_tree_rows_follow_the_js_defaults() {
    let (name, value) =
        xml::tree("<r a=\"1\"><item>x</item><item><n>1</n></item><one><k>v</k></one></r>").unwrap();
    let rows = tree::xml_rows(&name, &value, &tree::Toggles::new());
    let names: Vec<_> = rows
        .iter()
        .map(|r| (r.depth, r.name.clone().unwrap_or_default()))
        .collect();
    assert_eq!(
        names,
        [
            (0, "r".to_owned()),
            (1, "_a".into()),
            (1, "item".into()),
            (2, "0".into()),
            (2, "1".into()),
            (1, "one".into()),
        ]
    );
    // Pointers resolve into the model.
    for row in &rows {
        assert!(row.pointer.is_empty() || value.pointer(&row.pointer).is_some());
    }
}

// ------------------------------------------------------------- highlighter

fn assert_covers(line: &str, lang: Lang) {
    let spans = spans(line, lang);
    let mut at = 0;
    for (range, _) in &spans {
        assert_eq!(range.start, at, "{line:?} {lang:?} {spans:?}");
        assert!(range.end > range.start, "{line:?} {lang:?}");
        assert!(line.is_char_boundary(range.end));
        at = range.end;
    }
    assert_eq!(at, line.len(), "{line:?} {lang:?}");
}

#[test]
fn highlighter_spans_cover_every_line() {
    let lines = [
        "",
        " ",
        "\"",
        "\"abc",
        "\"a\\",
        "\"a\\\"",
        "'",
        "`x",
        "\\",
        "-",
        "--1",
        "1.2.3e+-",
        "é",
        "😀\"😀\":😀",
        "\"k\" : \"v\"",
        "<",
        "</",
        "<!",
        "<?",
        "<!--",
        "<!-- x",
        "-->",
        "<a",
        "<a b",
        "<a b=",
        "<a b='",
        "<a b=\"x\"",
        "<a/",
        "<é ü='ö'>ß</é>",
        "a < b > c",
        "/*",
        "/* x",
        "/* x */ y",
        "//",
        "/",
        "x = /re/g;",
        "$a_b1 = é1;",
        "{[(,;:)]}",
        "\t\r",
        "null true false undefined NaN",
    ];
    for line in lines {
        for lang in [Lang::Json, Lang::Xml, Lang::JavaScript, Lang::Plain] {
            if !line.is_empty() {
                assert_covers(line, lang);
            } else {
                assert!(spans(line, lang).iter().all(|(r, _)| r.is_empty()));
            }
        }
    }
}

#[test]
fn highlighter_token_edge_cases() {
    let kinds = |line: &str, lang| -> Vec<(String, Tok)> {
        spans(line, lang)
            .into_iter()
            .map(|(r, t)| (line[r].to_owned(), t))
            .collect()
    };
    // An escaped backslash ends before the quote, which then closes.
    assert_eq!(
        kinds(r#""a\\": 1"#, Lang::Json)[0],
        (r#""a\\""#.to_owned(), Tok::Key)
    );
    // An unterminated string runs to the end of the line.
    assert_eq!(
        kinds("\"abc: 1", Lang::Json),
        [("\"abc: 1".to_owned(), Tok::Str)]
    );
    // A key is a string followed by ':' after spaces.
    assert_eq!(kinds("\"k\"   :", Lang::Json)[0].1, Tok::Key);
    // Non-ASCII outside strings stays plain and whole.
    assert_eq!(kinds("é", Lang::Json), [("é".to_owned(), Tok::Plain)]);
    assert_eq!(
        kinds("<!-- a --><b>", Lang::Xml),
        [
            ("<!-- a -->".to_owned(), Tok::Comment),
            ("<b>".to_owned(), Tok::Tag)
        ]
    );
    assert_eq!(
        kinds("let x", Lang::JavaScript)[0],
        ("let".to_owned(), Tok::Tag)
    );
    assert_eq!(kinds("letter", Lang::JavaScript)[0].1, Tok::Plain);
    assert_eq!(
        kinds("/* a */1", Lang::JavaScript),
        [
            ("/* a */".to_owned(), Tok::Comment),
            ("1".to_owned(), Tok::Number)
        ]
    );
}

#[test]
fn highlighting_a_one_mib_line_is_linear() {
    let json_line = r#""key": "value with \"escapes\"", "n": -1.5e3, "ok": true, "#.repeat(16_384);
    let xml_line = r#"<a href="x" data-y='z'>text</a><!-- c -->"#.repeat(24_000);
    let js_line = "const a = 'x'; /* c */ foo(1, b); ".repeat(30_000);
    for (line, lang) in [
        (&json_line, Lang::Json),
        (&xml_line, Lang::Xml),
        (&js_line, Lang::JavaScript),
    ] {
        timed(Duration::from_secs(2), "highlight 1 MiB line", || {
            assert_covers(line, lang)
        });
    }
    // Pathological: many quotes on one line.
    let quotes = "\"".repeat(1 << 20);
    timed(Duration::from_secs(2), "1 MiB of quotes", || {
        assert_covers(&quotes, Lang::Json)
    });
    let tags = "<".repeat(1 << 20);
    timed(Duration::from_secs(2), "1 MiB of '<'", || {
        assert_covers(&tags, Lang::Xml)
    });
}

// ----------------------------------------------------------------- links

fn found(text: &str) -> Vec<&str> {
    format::links(text).into_iter().map(|r| &text[r]).collect()
}

#[test]
fn links_are_http_and_https_only() {
    assert_eq!(found("https://a.test"), ["https://a.test"]);
    assert_eq!(found("HTTPS://A.TEST/X"), ["HTTPS://A.TEST/X"]);
    assert_eq!(found("\"https://a.test/x\""), ["https://a.test/x"]);
    assert_eq!(found("<https://a.test/x>"), ["https://a.test/x"]);
    assert_eq!(
        found("http://localhost:3000/api?x=1#frag, then"),
        ["http://localhost:3000/api?x=1#frag"]
    );
    assert_eq!(
        found("a https://a.test b http://b.test c"),
        ["https://a.test", "http://b.test"]
    );
    assert_eq!(found("→https://a.test 中文"), ["https://a.test"]);
    for none in [
        "ftp://a.test",
        "mailto:a@b.test",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "//a.test/x",
        "xhttps://a.test",
        "https://",
        "http:// a.test",
        "",
        "data:text/html,<b>https</b>",
    ] {
        assert!(found(none).is_empty(), "{none}");
    }
    assert!(format::is_http_url("http://[::1]:80/"));
    assert!(!format::is_http_url("http://"));
    // WHATWG URL (new URL in JS, the url crate here) reads "https:/a" as https://a/.
    assert!(format::is_http_url("https:/a"));
    // Never panics on any byte position.
    let text = "é https://ü.test/ö?ß=1. 😀http://x.test,😀";
    let _ = found(text);
}

#[test]
#[ignore = "Accepted difference: fuzzy www./bare-domain links are not made (only http(s):// links); balanced closing brackets are kept as linkify-it does"]
fn links_follow_linkify_it() {
    assert_eq!(
        found("see https://en.wikipedia.org/wiki/Foo_(bar) now"),
        ["https://en.wikipedia.org/wiki/Foo_(bar)"]
    );
    assert_eq!(found("go to www.example.com now"), ["www.example.com"]);
}

#[test]
fn links_on_a_long_line_are_linear() {
    // 600 KiB: 15k links on one line, as minified JSON shows in the Raw preview.
    let line = "\"url\":\"https://api.example.com/items/1\",".repeat(15_000);
    let found = timed(Duration::from_secs(2), "links on a 600 KiB line", || {
        format::links(&line).len()
    });
    assert_eq!(found, 15_000);
}

// --------------------------------------------------------- download names

fn name(headers: &[(&str, &str)], url: &str) -> String {
    let headers: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    format::download_name(&headers, url)
}

#[test]
fn download_names_like_save_response_to_file() {
    // content-disposition first.
    assert_eq!(
        name(
            &[("content-disposition", "attachment; filename=report.csv")],
            "https://x.test/a.json"
        ),
        "report.csv"
    );
    assert_eq!(
        name(
            &[("Content-Disposition", "attachment; FileName=\"r.pdf\"")],
            ""
        ),
        "r.pdf"
    );
    // No usable disposition: the URL's last path segment with an extension.
    for (url, expected) in [
        ("https://x.test/files/data.tar.gz?x=1#y", "data.tar.gz"),
        ("https://x.test/.hidden", ".hidden"),
        ("https://x.test/a.", "response.txt"),
        ("https://x.test/a.b.", "a.b."),
        ("https://x.test/my file.txt", "my%20file.txt"),
        ("https://x.test/dir.d/", "response.txt"),
        ("https://x.test", "response.txt"),
    ] {
        assert_eq!(
            name(&[("content-disposition", "inline")], url),
            expected,
            "{url}"
        );
    }
    // Else response.{mime.extension(content-type)}.
    for (ct, ext) in [
        ("application/json; charset=utf-8", "json"),
        ("Application/JSON", "json"),
        ("text/plain", "txt"),
        ("text/html", "html"),
        ("application/xml", "xml"),
        ("text/xml", "xml"),
        ("image/png", "png"),
        ("image/jpeg", "jpeg"),
        ("image/svg+xml", "svg"),
        ("application/pdf", "pdf"),
        ("application/octet-stream", "bin"),
        ("application/vnd.api+json", "txt"),
        ("", "txt"),
    ] {
        assert_eq!(
            name(&[("content-type", ct)], "https://x.test/api"),
            format!("response.{ext}"),
            "{ct}"
        );
    }
}

#[test]
fn download_name_parses_content_disposition_fully() {
    assert_eq!(
        name(
            &[(
                "content-disposition",
                "attachment; filename*=UTF-8''na%C3%AFve.txt"
            )],
            ""
        ),
        "naïve.txt"
    );
    assert_eq!(
        name(
            &[("content-disposition", "attachment; filename=\"a;b.txt\"")],
            ""
        ),
        "a;b.txt"
    );
    assert_eq!(
        name(
            &[("content-disposition", "attachment; filename=\"a\\\"b.txt\"")],
            ""
        ),
        "a\"b.txt"
    );
}

#[test]
#[ignore = "Accepted difference: the extension table covers common response types only, not all of mime-db; unknown types fall back to txt"]
fn download_extension_follows_mime_types() {
    for (ct, ext) in [
        ("audio/mpeg", "mpga"),
        ("audio/ogg", "oga"),
        (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        ),
        ("application/msword", "doc"),
        ("text/calendar", "ics"),
        ("application/wasm", "wasm"),
        ("font/woff2", "woff2"),
    ] {
        assert_eq!(
            name(&[("content-type", ct)], ""),
            format!("response.{ext}"),
            "{ct}"
        );
    }
}

// ------------------------------------------------ tests tab and threshold

#[test]
fn tests_tab_groups_and_label() {
    let row = |passed: bool| TestRow {
        name: "t".into(),
        passed,
        error: (!passed).then(|| "e".into()),
    };
    let mut results = TestResults::default();
    for (phase, group) in [
        ("PRE-REQUEST", 0),
        ("Post Response", 1),
        ("post-response script", 1),
        ("assertions", 3),
        ("Assertions", 3),
        ("assertion", 2),
        ("", 2),
        ("whatever", 2),
    ] {
        let before = results.counts();
        results.push(phase, row(true));
        let after = results.counts();
        assert_eq!(after[group], before[group] + 1, "{phase}");
    }
    results.push("Tests", row(false));
    results.push("Pre-request", row(false));
    assert_eq!(results.mark(), Mark::Tinted(2, red()));
}

fn reply(raw: Vec<u8>, content_type: &str) -> Reply {
    Reply {
        status: 200,
        elapsed: Duration::ZERO,
        headers: vec![("content-type".into(), content_type.into())],
        view: Arc::new(Body::new(&raw)),
        raw: Arc::from(raw),
        reason: None,
        failed: false,
        url: "https://x.test/a".into(),
        results: Default::default(),
        logs: Vec::new(),
        errors: Vec::new(),
        script_errors: Vec::new(),
    }
}

fn frame(viewer: &mut Viewer, reply: &Reply) {
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let host = Host {
                path: None,
                stacked: false,
            };
            let _ = viewer.show(ui, reply, host);
        });
    });
}

#[test]
fn test_groups_open_when_their_counts_change() {
    let row = TestRow {
        name: "t".into(),
        passed: true,
        error: None,
    };
    let mut r = reply(b"{}".to_vec(), "application/json");
    r.results.push("Tests", row.clone());
    r.results.push("Assertions", row.clone());
    r.results.push("Assertions", row.clone());
    let mut viewer = Viewer::default();
    viewer.on_reply(&r);
    viewer.pane = Pane::Tests;
    frame(&mut viewer, &r);
    assert_eq!(viewer.tests_open, [false, false, true, true]);
    // A folded group stays folded while the counts stay the same.
    viewer.tests_open[2] = false;
    frame(&mut viewer, &r);
    assert_eq!(viewer.tests_open, [false, false, false, true]);
    // New counts open every group that has results again.
    r.results.push("Pre-request", row);
    frame(&mut viewer, &r);
    assert_eq!(viewer.tests_open, [true, false, true, true]);
}

#[test]
fn large_response_warning_starts_above_ten_mib() {
    assert_eq!(MAX_PREVIEW_BYTES, 10 * 1024 * 1024);
    // At the limit the editor prepares the body; one byte more shows the
    // warning and prepares nothing (JS: size > maxPreviewSizeMB * 1024 * 1024).
    for (len, warned) in [(MAX_PREVIEW_BYTES, false), (MAX_PREVIEW_BYTES + 1, true)] {
        let r = reply(vec![b'a'; len], "text/plain");
        let mut viewer = Viewer::default();
        viewer.on_reply(&r);
        frame(&mut viewer, &r);
        assert_eq!(viewer.format(), Format::Raw);
        assert_eq!(
            viewer.pending_body.is_none() && viewer.body.is_none(),
            warned,
            "{len}"
        );
    }
}
