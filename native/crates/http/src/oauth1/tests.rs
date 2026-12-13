use super::*;
use reqwest::Url;
use rsa::{pkcs1::EncodeRsaPrivateKey, pkcs8::EncodePrivateKey, RsaPublicKey};

fn config(fields: &[(&str, &str)]) -> OAuth1 {
    OAuth1::new(
        fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        None,
    )
}

#[test]
fn oauth_photo_reference_signature() {
    // OAuth Core 1.0, Appendix A.5.1.
    let auth = config(&[
        ("consumerKey", "dpf43f3p2l4k3l03"),
        ("consumerSecret", "kd94hf93k423kf44"),
        ("accessToken", "nnch734d00sl2jdk"),
        ("accessTokenSecret", "pfkkdhi9sl3r4s00"),
        ("timestamp", "1191242096"),
        ("nonce", "kllo9940pd9333jh"),
        ("realm", r#"a"b\c"#),
    ]);
    let mut req = Request::new(
        Method::GET,
        Url::parse("http://PHOTOS.example.net:80/photos?file=vacation.jpg&size=original#ignored")
            .unwrap(),
    );
    auth.apply(&mut req).unwrap();
    let header = &req.headers()[AUTHORIZATION];
    assert!(header.is_sensitive());
    let value = header.to_str().unwrap();
    assert!(value.starts_with(r#"OAuth realm="a\"b\\c", "#));
    assert!(value.contains(r#"oauth_signature="tR3%2BTy81lMeYAr%2FFid0kMTYa%2FWM%3D""#));
}

#[test]
fn duplicate_form_and_query_vectors() {
    // Independently calculated using Python hmac with UTF-8 percent-encoded pairs.
    for (method, expected) in [
        ("HMAC-SHA256", "objYzQk7QtlRckvI16PBrtTBaqujODr/ajerCG3Mhfk="),
        ("HMAC-SHA512", "d7GzJ0RUuUAlHL4xMNP7pz75Qc0QszguWI6atb1IQtF3Yu2ju+WD2RgGzGyoeBbHMnEwjGRxydI16OhIHP2Gmw=="),
    ] {
        let auth = config(&[
            ("consumerKey","test"), ("consumerSecret","k!"),
            ("accessToken","tok"), ("accessTokenSecret","t/"),
            ("timestamp","1234567890"), ("nonce","123"),
            ("callbackUrl","https://callback.example/hi"), ("verifier","it!"),
            ("signatureMethod",method), ("includeBodyHash","true"), ("placement","query"),
        ]);
        let mut req = Request::new(Method::POST, Url::parse("https://example.com:8443/resource?k=a+b&empty=").unwrap());
        req.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("Application/X-WWW-Form-Urlencoded; charset=utf-8"));
        *req.body_mut() = Some("k=b&k=a+b&msg=caf%C3%A9".into());
        auth.apply(&mut req).unwrap();
        let params = req.url().query_pairs().collect::<BTreeMap<_,_>>();
        assert_eq!(params["oauth_signature"], expected);
        assert!(!params.contains_key("oauth_body_hash"));
        assert!(!req.headers().contains_key(AUTHORIZATION));
    }
}

#[test]
fn rsa_pkcs1_and_pkcs8() {
    let private = RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
    let public = RsaPublicKey::from(&private);
    let pkcs1 = private.to_pkcs1_pem(Default::default()).unwrap();
    let pkcs8 = private.to_pkcs8_pem(Default::default()).unwrap();
    for (method, key, scheme) in [
        ("RSA-SHA1", &pkcs1, Pkcs1v15Sign::new::<Sha1>()),
        ("RSA-SHA256", &pkcs8, Pkcs1v15Sign::new::<Sha256>()),
        ("RSA-SHA512", &pkcs1, Pkcs1v15Sign::new::<Sha512>()),
    ] {
        let auth = config(&[("signatureMethod", method), ("privateKey", key)]);
        let sig = STANDARD.decode(auth.signature("test").unwrap()).unwrap();
        public
            .verify(scheme, &digest(method, b"test"), &sig)
            .unwrap();
    }
}

#[test]
fn unsupported_method_and_invalid_key_fail_without_exposing_fields() {
    for method in ["unknown", "RSA-SHA256"] {
        let auth = config(&[("signatureMethod", method), ("privateKey", "synthetic")]);
        let err = auth.signature("test").unwrap_err();
        assert!(!err.to_string().contains("synthetic"));
    }
}

#[test]
fn rsa_file_reference_is_scoped_to_the_collection() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("collection");
    std::fs::create_dir(&root).unwrap();
    let private = RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
    let pem = private.to_pkcs8_pem(Default::default()).unwrap();
    std::fs::write(root.join("test.pem"), pem.as_bytes()).unwrap();
    std::fs::write(dir.path().join("external.pem"), pem.as_bytes()).unwrap();
    let sign = |path: &str, collection: Option<&Path>| {
        OAuth1::new(
            vec![
                ("signatureMethod".into(), "RSA-SHA256".into()),
                ("privateKey".into(), format!("@file({path})")),
            ],
            collection,
        )
        .signature("test")
    };
    let signature = STANDARD
        .decode(sign("test.pem", Some(&root)).unwrap())
        .unwrap();
    RsaPublicKey::from(&private)
        .verify(
            Pkcs1v15Sign::new::<Sha256>(),
            &Sha256::digest(b"test"),
            &signature,
        )
        .unwrap();
    assert!(sign("../external.pem", Some(&root)).is_err());
    assert!(sign(root.join("test.pem").to_str().unwrap(), None).is_err());
}
