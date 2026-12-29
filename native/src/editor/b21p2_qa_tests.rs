//! B21 part 2 QA: the Headers tab's inherited and default rows against
//! Bruno's getInheritedHeaders / filterUnclaimedHeaders, and table column
//! resizing against EditableTable's MIN_COLUMN_WIDTH.
use super::headers::{inherited, unclaimed_defaults, HeaderSource};
use super::*;
use crate::default_headers::Version;
use std::path::PathBuf;

fn h(name: &str, value: &str, enabled: bool) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled,
        ..Default::default()
    }
}

fn source(folder: Option<&str>, name: &str, headers: Vec<Field>) -> HeaderSource {
    HeaderSource {
        folder: folder.map(PathBuf::from),
        name: name.into(),
        headers,
    }
}

#[test]
fn qa_inherited_rows_follow_bruno() {
    let sources = [
        source(
            None,
            "api",
            vec![
                h("X-A", "c1", true),
                h("X-B", "c", true),
                h("x-a", "c2", true),
                h("", "nameless", true),
                h("X-Off", "c", false),
            ],
        ),
        source(
            Some("/c/f"),
            "f",
            vec![h("X-B", "f", true), h("X-Off", "f", true)],
        ),
    ];
    // A disabled request header claims nothing; an enabled one does, in
    // any case.
    let request = [h("x-off", "r", false), h("X-a", "r", true)];
    let rows = inherited(&sources, &request);
    let got: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|r| {
            (
                r.header.name.as_str(),
                r.header.value.as_str(),
                r.source.as_str(),
            )
        })
        .collect();
    // Collection first; X-B taken by the folder; X-Off from the folder (the
    // collection's is off); the nameless header never listed.
    assert_eq!(got, [("X-B", "f", "f"), ("X-Off", "f", "f")]);
    let rows = inherited(&sources, &[]);
    let got: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r.header.name.as_str(), r.header.value.as_str()))
        .collect();
    // Bruno's Map: the second x-a replaces the first's value in its place.
    assert_eq!(got, [("x-a", "c2"), ("X-B", "f"), ("X-Off", "f")]);
    assert_eq!(rows[0].link_label(), "Open headers in collection “api”");
    assert_eq!(rows[1].link_label(), "Open headers in folder “f”");
    let unnamed = super::headers::Inherited {
        header: h("X", "1", true),
        folder: None,
        source: String::new(),
    };
    assert_eq!(unnamed.link_label(), "Open headers in collection “Unnamed”");
}

#[test]
fn qa_unclaimed_defaults_by_request_and_inherited_names() {
    let sources = [source(None, "api", vec![h("connection", "close", true)])];
    let request = [h("user-agent", "mine", true), h("Accept", "x", false)];
    let rows = inherited(&sources, &request);
    let names: Vec<&str> = unclaimed_defaults(Version::Http1, &request, &rows)
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, ["Accept", "Accept-Encoding", "Host"]);
    // HTTP/2: a request `Host` header does not claim `:authority`.
    let names: Vec<&str> = unclaimed_defaults(Version::Http2, &[h("Host", "x", true)], &[])
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(
        names,
        ["User-Agent", "Accept", "Accept-Encoding", ":authority"]
    );
}

/// EditableTable keeps each side of a dragged divider at least 80 px; a
/// table too narrow for that never gets a negative or overflowing column.
#[test]
fn qa_resize_keeps_columns_within_the_table() {
    for inner in [120., 200., 260., 900.] {
        for descriptions in [false, true] {
            for handle in [0, usize::from(descriptions)] {
                for dx in [-1000., -50., 0., 50., 1000.] {
                    let start = [if descriptions { 0.23 } else { 0.4 }, 0.32];
                    let w = resize_columns(start, handle, dx, inner, descriptions);
                    let key = w[0] * inner;
                    let description = if descriptions { w[1] * inner } else { 0. };
                    let value = inner - key - description;
                    let ctx = format!("{inner} {descriptions} {handle} {dx}: {w:?}");
                    assert!(key >= 0. && description >= 0. && value >= -0.01, "{ctx}");
                    if inner >= 900. {
                        assert!(key >= 79.9 && value >= 79.9, "{ctx}");
                        if descriptions {
                            assert!(description >= 79.9, "{ctx}");
                        }
                    }
                }
            }
        }
    }
    // A drag far right stops with 80 px left for the value column.
    let w = resize_columns([0.4, 0.32], 0, 10_000., 1000., false);
    assert!((w[0] * 1000. - 920.).abs() < 0.01, "{w:?}");
}
