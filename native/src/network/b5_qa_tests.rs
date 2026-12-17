//! QA B5: what the Collection Settings page saves (bruno.json proxy and
//! client certificates) must be usable by the request engine. Bruno's
//! cert-utils matches certificate domains with a loose regex and its
//! shouldUseProxy skips bypass entries it cannot use; neither fails a
//! request because of a domain or bypass entry.
use super::*;
use crate::collconfig::{Cert, ConfigFile, ProxyMode};

fn resolve(root: &Path) -> Result<Network> {
    Settings::default().resolve(Some(root), &Dotenv::new())
}

/// A certificate saved through the Settings page with the domain typed as
/// Bruno documents it.
fn save_cert(root: &Path, domain: &str) {
    let mut file = ConfigFile::open(root).unwrap();
    file.config.certs = vec![Cert {
        domain: domain.into(),
        cert_file: "c.pem".into(),
        key_file: "c.key".into(),
        ..Cert::default()
    }];
    file.save().unwrap();
}

#[test]
fn saved_plain_and_wildcard_domains_resolve() -> Result<()> {
    for domain in [
        "example.org",
        "*.example.org",
        "localhost:8443",
        "https://example.org",
    ] {
        let temp = tempfile::tempdir()?;
        save_cert(temp.path(), domain);
        assert_eq!(resolve(temp.path())?.certificates.len(), 1, "{domain}");
    }
    Ok(())
}

/// The Add Client Certificate form accepts any non-blank domain and
/// shows https:// grpcs:// wss:// as prefixes; Bruno's regex accepts
/// `api-*.example.org`, `wss://host` and `grpcs://host`. Natively each one
/// makes the whole collection's network settings fail to resolve.
#[test]
fn domains_bruno_accepts_do_not_break_requests() {
    for domain in [
        "wss://example.org",
        "grpcs://example.org",
        "api-*.example.org",
    ] {
        let temp = tempfile::tempdir().unwrap();
        assert!(crate::collconfig::cert_errors(&Cert {
            domain: domain.into(),
            cert_file: "c.pem".into(),
            key_file: "c.key".into(),
            ..Cert::default()
        })
        .is_empty());
        save_cert(temp.path(), domain);
        assert!(resolve(temp.path()).is_ok(), "{domain}");
    }
}

fn save_proxy(root: &Path, bypass: &str) {
    let mut file = ConfigFile::open(root).unwrap();
    file.config.proxy.mode = ProxyMode::Custom;
    file.config.proxy.hostname = "proxy.local".into();
    file.config.proxy.port = "3128".into();
    file.config.proxy.bypass = bypass.into();
    file.save().unwrap();
}

#[test]
fn saved_proxy_and_bypass_rules_resolve() -> Result<()> {
    let temp = tempfile::tempdir()?;
    save_proxy(
        temp.path(),
        "localhost, .internal;*.corp.example 127.0.0.1:8080",
    );
    let expected = Proxy::manual(
        "http",
        "proxy.local",
        Some(3128),
        None,
        "localhost, .internal;*.corp.example 127.0.0.1:8080",
    )?;
    assert!(resolve(temp.path())?.proxy == expected);
    // Off and Inherit saved from the page.
    let mut file = ConfigFile::open(temp.path())?;
    file.config.proxy.mode = ProxyMode::Off;
    file.save()?;
    assert!(resolve(temp.path())?.proxy == Proxy::Direct);
    Ok(())
}

/// shouldUseProxy compares an entry it cannot parse as an exact host, so
/// `192.168.*`, `<local>` or `10.0.0.0/8` never match but never fail.
/// Natively one such entry, accepted by the page, fails every request.
#[test]
fn bypass_entries_bruno_tolerates_do_not_break_requests() {
    for bypass in [
        "localhost, 192.168.*",
        "<local>",
        "10.0.0.0/8",
        "localhost:*",
    ] {
        let temp = tempfile::tempdir().unwrap();
        save_proxy(temp.path(), bypass);
        assert!(resolve(temp.path()).is_ok(), "{bypass}");
    }
}
