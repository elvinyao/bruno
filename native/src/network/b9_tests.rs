//! B9: Preferences > General's request settings, stored as Bruno's
//! `request` preferences, and what they change in the network.
use super::*;

#[test]
fn request_preferences_default_like_brunos_store() {
    let prefs = RequestPrefs::default();
    assert!(prefs.ssl_verification);
    assert_eq!(prefs.http_version, "http1");
    assert!(prefs.keep_default_ca_certificates.enabled);
    assert!(prefs.store_cookies && prefs.send_cookies);
    assert_eq!(prefs.timeout, 0);
    assert!(!prefs.oauth2.use_system_browser);
    assert_eq!(prefs.version(), HttpVersion::Http1);
    let settings: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.request.general, prefs);
}

#[test]
fn request_preferences_round_trip_under_brunos_keys() -> Result<()> {
    let settings: Settings = serde_json::from_str(
        r#"{"request":{
            "sslVerification":false,"httpVersion":"http2",
            "keepDefaultCaCertificates":{"enabled":false},
            "storeCookies":false,"sendCookies":false,"timeout":"2500",
            "oauth2":{"useSystemBrowser":true},
            "customCaCertificate":{"enabled":true,"filePath":"/etc/ca.pem"},
            "clientCertificates":{"certs":[]}
        }}"#,
    )?;
    let general = &settings.request.general;
    assert!(!general.ssl_verification);
    assert_eq!(general.version(), HttpVersion::Http2);
    assert!(!general.keep_default_ca_certificates.enabled);
    assert!(!general.store_cookies && !general.send_cookies);
    assert_eq!(general.timeout, 2500);
    assert!(general.oauth2.use_system_browser);
    let json = serde_json::to_value(&settings)?;
    let request = &json["request"];
    assert_eq!(request["sslVerification"], false);
    assert_eq!(request["httpVersion"], "http2");
    assert_eq!(request["keepDefaultCaCertificates"]["enabled"], false);
    assert_eq!(request["timeout"], 2500);
    assert_eq!(request["oauth2"]["useSystemBrowser"], true);
    assert_eq!(request["customCaCertificate"]["filePath"], "/etc/ca.pem");
    // Writing keeps every other setting.
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("network.json");
    settings.write(&path)?;
    let back = Settings::read(&path)?;
    assert_eq!(back.request.general, settings.request.general);
    assert_eq!(
        back.request.custom_ca_certificate,
        settings.request.custom_ca_certificate
    );
    Ok(())
}

#[test]
fn stored_timeouts_and_versions_read_leniently() {
    let timeout = |json: &str| {
        serde_json::from_str::<RequestPrefs>(&format!(r#"{{"timeout":{json}}}"#))
            .unwrap()
            .timeout
    };
    assert_eq!(timeout("1500"), 1500);
    assert_eq!(timeout("1500.9"), 1500);
    assert_eq!(timeout(r#""300""#), 300);
    assert_eq!(timeout("-4"), 0);
    assert_eq!(timeout("null"), 0);
    assert_eq!(timeout(r#""soon""#), 0);
    let version = |id: &str| {
        RequestPrefs {
            http_version: id.into(),
            ..Default::default()
        }
        .version()
    };
    assert_eq!(version("auto"), HttpVersion::Auto);
    assert_eq!(version("http2"), HttpVersion::Http2);
    assert_eq!(version("http3"), HttpVersion::Http1);
}

#[test]
fn general_preferences_shape_the_network() -> Result<()> {
    let settings: Settings = serde_json::from_str(
        r#"{"request":{"sslVerification":false,"httpVersion":"auto",
            "keepDefaultCaCertificates":{"enabled":false},
            "storeCookies":false,"sendCookies":true}}"#,
    )?;
    let network = settings.resolve(None, &Dotenv::new())?;
    assert!(!network.tls.verify);
    assert!(!network.tls.builtin_roots);
    // Without a custom CA the bundled roots are always kept.
    assert!(network
        .tls
        .keeps_builtin_roots(network.ca_bundle.as_deref()));
    assert!(!network.cookies.store);
    assert!(network.cookies.send);
    assert_eq!(network.http_version, HttpVersion::Auto);
    let defaults = Settings::default().resolve(None, &Dotenv::new())?;
    assert!(defaults.tls.verify && defaults.cookies.store && defaults.cookies.send);
    assert_eq!(defaults.http_version, HttpVersion::Http1);
    Ok(())
}

#[test]
fn a_custom_ca_counts_once_a_file_is_chosen() -> Result<()> {
    let ca = |json: &str| -> Result<Option<PathBuf>> {
        let settings: Settings = serde_json::from_str(&format!(
            r#"{{"request":{{"customCaCertificate":{json}}}}}"#
        ))?;
        Ok(settings.resolve(None, &Dotenv::new())?.ca_bundle)
    };
    // Enabled with no file yet, as Bruno allows before Select File.
    assert_eq!(ca(r#"{"enabled":true,"filePath":null}"#)?, None);
    assert_eq!(ca(r#"{"enabled":true,"filePath":""}"#)?, None);
    assert_eq!(ca(r#"{"enabled":false,"filePath":"/etc/ca.pem"}"#)?, None);
    let absolute = std::env::temp_dir().join("ca.pem");
    assert_eq!(
        ca(&format!(
            r#"{{"enabled":true,"filePath":{}}}"#,
            serde_json::to_string(&absolute)?
        ))?,
        Some(absolute)
    );
    assert!(ca(r#"{"enabled":true,"filePath":"relative.pem"}"#).is_err());
    // Preferences > General refuses to save one, before writing anything.
    let relative = Ca {
        enabled: true,
        file_path: Some("relative.pem".into()),
    };
    let error = save_general(&RequestPrefs::default(), &relative).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Select an absolute path for the CA bundle"
    );
    Ok(())
}

#[test]
fn new_settings_keep_the_sessions_cookies() -> Result<()> {
    let first = Client::with_network(Network::default())?;
    let second = first.rebuild(Network {
        http_version: HttpVersion::Http2,
        ..Default::default()
    })?;
    assert_eq!(second.network().http_version, HttpVersion::Http2);
    assert!(first.shares_cookies_with(&second));
    Ok(())
}
