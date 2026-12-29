//! Bruno's runtime default headers (`@usebruno/common` default-headers):
//! the headers every HTTP send adds unless the request sets them or lists
//! them in `settings.omitHeaders`, and their rows in the Headers tab.

/// One default header as the Headers tab lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultHeader {
    pub name: &'static str,
    /// What is sent (the UI's value cell).
    pub value: String,
    /// False for Host: required by HTTP, its checkbox is disabled.
    pub omittable: bool,
    /// What the HTTP version setting adds to its hint.
    pub note: Option<&'static str>,
}

/// The Bruno version this app follows (bruno-electron and bruno-app at the
/// ported dotenv build), which Bruno puts in its User-Agent.
pub const BRUNO_VERSION: &str = "2.0.0";

/// Bruno's `getBrunoRuntimeUserAgent(version)`, as its Axios instance sends
/// it (`bruno-runtime/${app.getVersion()}`).
pub fn user_agent() -> String {
    format!("bruno-runtime/{BRUNO_VERSION}")
}

/// What Bruno's Accept default is (Axios' common header).
pub const ACCEPT: &str = "application/json, text/plain, */*";
/// What this app's HTTP client accepts and decodes (Axios also lists
/// `compress`, which the client cannot decode).
pub const ACCEPT_ENCODING: &str = "gzip, deflate, br";

/// The preview of an HTTP version setting, as Bruno's HTTP_VERSION_PREVIEW.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Version {
    #[default]
    Http1,
    Http2,
    Auto,
}

/// Bruno's `getBrunoDefaultHeaders({ httpVersion })`.
pub fn defaults(version: Version) -> Vec<DefaultHeader> {
    let header = |name, value: &str, omittable| DefaultHeader {
        name,
        value: value.to_owned(),
        omittable,
        note: None,
    };
    let mut list = vec![
        header("User-Agent", &user_agent(), true),
        header("Accept", ACCEPT, true),
        header("Accept-Encoding", ACCEPT_ENCODING, true),
        header("Connection", "keep-alive", true),
        header("Host", "<derived from request URL>", false),
    ];
    match version {
        Version::Http1 => {}
        Version::Http2 => {
            list.retain(|h| h.name != "Connection");
            if let Some(host) = list.iter_mut().find(|h| h.name == "Host") {
                host.name = ":authority";
            }
        }
        Version::Auto => {
            for h in &mut list {
                h.note = match h.name {
                    "Connection" => Some("Not sent if HTTP/2 is negotiated (forbidden in HTTP/2)"),
                    "Host" => Some("Sent as :authority if HTTP/2 is negotiated"),
                    _ => None,
                };
            }
        }
    }
    list
}

/// The info hint of a default header row (Bruno's `defaultHeaderHint`).
pub fn hint(header: &DefaultHeader) -> String {
    let base = if header.omittable {
        "Automatically added at runtime"
    } else {
        "Automatically added at runtime. Required by HTTP, cannot be omitted"
    };
    match header.note {
        Some(note) => format!("{base}. {note}"),
        None => base.to_owned(),
    }
}

/// Whether `name` is in an `omitHeaders` list (any case).
pub fn omitted(omit: &[String], name: &str) -> bool {
    omit.iter().any(|o| o.trim().eq_ignore_ascii_case(name))
}

/// Bruno's toggle of a default header's checkbox (`updateOmitHeaders`):
/// checking removes it from the list, unchecking moves it to the end.
pub fn toggle(omit: &[String], name: &str, enabled: bool) -> Vec<String> {
    let mut next: Vec<String> = omit
        .iter()
        .filter(|o| !o.eq_ignore_ascii_case(name))
        .cloned()
        .collect();
    if !enabled {
        next.push(name.to_owned());
    }
    next
}

/// Add the defaults to the headers of an HTTP send, as Bruno's Axios
/// instance and Node do: a header the request (or a script) set wins,
/// a listed one is left out (Bruno's `applyOmitHeaders`), Host is the
/// connection's. Axios sends its defaults first.
///
/// `deleted` holds the names scripts removed (Bruno's `__headersToDelete`):
/// their default is not added, and a header of that name a script set
/// again with `req.setHeader` is dropped too, as Bruno's interceptor does
/// (Connection is only left off, as Bruno only turns keep-alive off).
/// Under forced HTTP/2 no Connection default is added (Bruno's HTTP/2
/// defaults have none).
pub fn apply(
    headers: &mut Vec<(String, String)>,
    omit: &[String],
    deleted: &[String],
    http2: bool,
) {
    let is_deleted = |name: &str| deleted.iter().any(|d| d.trim().eq_ignore_ascii_case(name));
    headers.retain(|(name, _)| {
        !is_deleted(name)
            || name.eq_ignore_ascii_case("host")
            || name.eq_ignore_ascii_case("connection")
    });
    let set = |name: &str| headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
    let mut added = Vec::new();
    for (name, value) in [
        ("User-Agent", user_agent()),
        ("Accept", ACCEPT.to_owned()),
        ("Accept-Encoding", ACCEPT_ENCODING.to_owned()),
        ("Connection", "keep-alive".to_owned()),
    ] {
        if http2 && name == "Connection" {
            continue;
        }
        if !set(name) && !omitted(omit, name) && !is_deleted(name) {
            added.push((name.to_owned(), value));
        }
    }
    added.append(headers);
    *headers = added;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_bruno_by_http_version() {
        let names = |v| defaults(v).into_iter().map(|h| h.name).collect::<Vec<_>>();
        assert_eq!(
            names(Version::Http1),
            [
                "User-Agent",
                "Accept",
                "Accept-Encoding",
                "Connection",
                "Host"
            ]
        );
        assert_eq!(
            names(Version::Http2),
            ["User-Agent", "Accept", "Accept-Encoding", ":authority"]
        );
        let auto = defaults(Version::Auto);
        assert_eq!(
            hint(&auto[3]),
            "Automatically added at runtime. Not sent if HTTP/2 is negotiated (forbidden in HTTP/2)"
        );
        assert_eq!(
            hint(&auto[4]),
            "Automatically added at runtime. Required by HTTP, cannot be omitted. Sent as :authority if HTTP/2 is negotiated"
        );
        assert_eq!(hint(&auto[0]), "Automatically added at runtime");
        assert_eq!(auto[0].value, "bruno-runtime/2.0.0");
    }

    #[test]
    fn omit_and_explicit_headers_as_bruno_applies_them() {
        let mut headers = vec![("accept".to_owned(), "text/csv".to_owned())];
        apply(
            &mut headers,
            &["User-Agent".into(), " connection ".into(), "Accept".into()],
            &[],
            false,
        );
        // Set by the request: kept even though listed; the rest added.
        assert_eq!(
            headers,
            [
                ("Accept-Encoding".to_owned(), ACCEPT_ENCODING.to_owned()),
                ("accept".to_owned(), "text/csv".to_owned()),
            ]
        );
        assert_eq!(
            toggle(&["Accept".into(), "user-agent".into()], "User-Agent", true),
            ["Accept"]
        );
        assert_eq!(
            toggle(&["Accept".into()], "Connection", false),
            ["Accept", "Connection"]
        );
    }

    /// Names a script removed are not added back, and a header re-set with
    /// `req.setHeader` after its removal is dropped as Bruno drops it; Host
    /// stays. Forced HTTP/2 gets no Connection.
    #[test]
    fn deleted_names_and_http2() {
        let mut headers = vec![
            ("user-agent".to_owned(), "mine".to_owned()),
            ("Host".to_owned(), "x.test".to_owned()),
        ];
        apply(
            &mut headers,
            &[],
            &["User-Agent".into(), "accept-encoding".into(), "host".into()],
            false,
        );
        assert_eq!(
            headers,
            [
                ("Accept".to_owned(), ACCEPT.to_owned()),
                ("Connection".to_owned(), "keep-alive".to_owned()),
                ("Host".to_owned(), "x.test".to_owned()),
            ]
        );
        let mut headers = Vec::new();
        apply(&mut headers, &[], &[], true);
        let names: Vec<_> = headers.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["User-Agent", "Accept", "Accept-Encoding"]);
    }
}
