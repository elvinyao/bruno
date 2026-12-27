//! QA B15: the sensitive field warning, path parameters from the URL and the
//! self-signed certificate hint, checked against Bruno's JS.

mod sensitive {
    use crate::codeedit::{Known, Scope};
    use crate::sensitive::{classify, MARK_AS_SECRET, USED_AS_PLAIN_TEXT};

    fn scope(value: &str, known: &Known) -> Option<&'static str> {
        classify(value, Some(known)).map(|w| w.scope)
    }

    #[test]
    fn messages_are_bruno_constants() {
        // `SENSITIVE_FIELD_WARNING` in utils/sensitive-fields.js.
        assert_eq!(
            USED_AS_PLAIN_TEXT,
            "Store sensitive info as a secret variable or in a .env file"
        );
        assert_eq!(
            MARK_AS_SECRET,
            "Mark the environment variable as secret for better security"
        );
        let mut k = Known::default();
        k.add(Scope::Folder, [("tok", "1")]);
        let w = classify("{{tok}}", Some(&k)).unwrap();
        // `scopedSensitiveWarning(name, scope)`.
        assert_eq!(
            w.message,
            "\"tok\" is a folder variable and is stored in plain text. Move it to an environment as a secret."
        );
    }

    #[test]
    fn plaintext_variable_and_process_env_cases_follow_classify() {
        let mut k = Known::default();
        k.add(Scope::Collection, [("c", "1")]);
        k.add(Scope::Environment, [("e", "1")]);
        let mut env = std::collections::BTreeMap::new();
        env.insert("X".to_owned(), "secret".to_owned());
        k.set_process_env(env);
        // Plain text always warns.
        assert_eq!(scope("hunter2", &k), Some("plaintext"));
        assert_eq!(scope("日本語のパスワード", &k), Some("plaintext"));
        assert_eq!(scope(" ", &k), Some("plaintext"));
        // process.env never resolves to a saved variable: no warning.
        assert_eq!(scope("{{process.env.X}}", &k), None);
        assert_eq!(scope("{{ process.env.X }}", &k), None);
        // ... but text beside it still does.
        assert_eq!(scope("Bearer {{process.env.X}}", &k), Some("plaintext"));
        // A non-secret environment variable asks to be marked secret, with
        // or without text beside it.
        assert_eq!(scope("{{e}}", &k), Some("environment"));
        assert_eq!(scope("x{{e}}", &k), Some("environment"));
        // Several references: the first saved one decides.
        assert_eq!(scope("{{process.env.X}}{{c}}", &k), Some("collection"));
        // JS returns at the first name that warns, in order.
        assert_eq!(scope("{{c}}{{e}}", &k), Some("collection"));
        assert_eq!(scope("{{e}}{{c}}", &k), Some("environment"));
        // Only whitespace outside the braces is no plain text.
        assert_eq!(scope("\t{{c}}\n", &k), Some("collection"));
        // Malformed references are plain text.
        assert_eq!(scope("{{c}", &k), Some("plaintext"));
        assert_eq!(scope("{{}}", &k), Some("plaintext"));
        // A name over several lines is still one reference (`[^}]+`).
        assert_eq!(scope("{{\nc\n}}", &k), Some("collection"));
    }

    #[test]
    fn long_and_odd_values_do_not_panic() {
        let k = Known::default();
        let long = "{{".repeat(50_000) + &"}".repeat(3) + "é{{";
        let start = std::time::Instant::now();
        let _ = classify(&long, Some(&k));
        let _ = classify("{{{{{{}}}}}}", Some(&k));
        let _ = classify("}}{{", Some(&k));
        let _ = classify("{{日本}}語{{", Some(&k));
        // Called every frame for each secret field: stays linear.
        assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_millis(500)));
    }

    #[test]
    fn runtime_shadowing_a_request_variable_still_warns() {
        // App::hand_known_at adds the request's vars, then runtime vars, to
        // one map, so the last one (runtime) wins and saved_scope is None.
        let mut k = Known::default();
        k.add(Scope::Request, [("tok", "1")]);
        k.add(Scope::Runtime, [("tok", "2")]);
        // JS: resolved.type === 'request' → scopedSensitiveWarning.
        assert_eq!(scope("{{tok}}", &k), Some("request"));
    }

    #[test]
    fn secret_environment_variable_shadowing_a_collection_variable_is_quiet() {
        // workspace.rs adds the environment's secret names (no values, D10)
        // after the collection rows, so the secret wins.
        let mut k = Known::default();
        k.add(Scope::Collection, [("token", "plain")]);
        k.add_secret_names(Scope::Environment, ["token"]);
        // Environment `token` is secret: JS skips it (isSecretEnvironmentVariable).
        assert_eq!(scope("{{token}}", &k), None);
    }

    #[test]
    fn bom_outside_the_braces_is_no_plain_text() {
        let mut k = Known::default();
        k.add(Scope::Collection, [("c", "1")]);
        assert_eq!(scope("\u{feff}{{c}}", &k), Some("collection"));
    }
}

mod path_params {
    use crate::query::path_names;

    #[test]
    fn names_follow_parse_path_params() {
        assert_eq!(path_names("{{baseUrl}}/users/:userId"), ["userId"]);
        assert_eq!(path_names("https://h:8080/a/:x/b/:y?z=:q"), ["x", "y"]);
        assert_eq!(path_names("localhost:3000/:id"), ["id"]);
        // OData keys, quoted or not, with the quote trimmed off the name.
        assert_eq!(
            path_names("/odata/Products(Id=:pid,Name=':name')"),
            ["pid", "name"]
        );
        assert_eq!(path_names("/odata/Get(:key)"), ["key"]);
        // `[:]([a-zA-Z_]\w*)`: a digit cannot start the name.
        assert!(path_names("/odata/Get(id=:1x)").is_empty());
        // A segment with text after the bracket is not OData.
        assert!(path_names("/odata/Get(id=:x)y").is_empty());
        // Segments are split on `/`, so `:a:b` is one name.
        assert_eq!(path_names("/:a:b"), ["a:b"]);
        // Odd input does not panic.
        for url in [
            "(", ")", "a(", "()", "/:", "?", "#", "{{", "}}", "{{?", "/(:)/x(",
        ] {
            let _ = path_names(url);
        }
    }

    #[test]
    fn non_ascii_names_are_percent_encoded_like_the_url_pathname() {
        // new URL('http:///日本/:名前').pathname → '/%E6%97%A5%E6%9C%AC/:%E5%90%8D%E5%89%8D'
        assert_eq!(path_names("/日本/:名前"), ["%E5%90%8D%E5%89%8D"]);
        assert_eq!(path_names("/a/:my id"), ["my%20id"]);
    }

    #[test]
    fn question_mark_inside_a_host_placeholder_hides_the_path() {
        // splitOnFirst keeps '{{a?b}}/:id' whole, then
        // new URL('http://{{a?b}}/:id').pathname === '/'.
        assert!(path_names("{{a?b}}/:id").is_empty());
    }
}

mod certificate_hint {
    use crate::response::certificate_hint;

    #[test]
    fn hint_text_and_triggers_follow_query_result() {
        let hint = certificate_hint("Error: self signed certificate").unwrap();
        assert_eq!(
            hint,
            "You can disable SSL verification in the Preferences.\nTo open the Preferences, click on the gear icon in the bottom left corner."
        );
        assert!(certificate_hint("SELF SIGNED CERTIFICATE IN CERTIFICATE CHAIN").is_some());
        // JS matches the exact phrase only.
        assert!(certificate_hint("self-signed").is_none());
        assert!(certificate_hint("certificate has expired").is_none());
        // Non-ASCII around the phrase is fine.
        assert!(certificate_hint("エラー: self signed certificate ✗").is_some());
    }
}
