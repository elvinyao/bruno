use super::*;
use std::time::Duration;

fn cookie(domain: &str, name: &str) -> StoredCookie {
    StoredCookie {
        domain: domain.into(),
        host_only: false,
        path: "/".into(),
        name: name.into(),
        value: "v".into(),
        expires: None,
        secure: false,
        http_only: false,
        same_site: String::new(),
    }
}

#[test]
fn groups_by_domain_and_searches_ignoring_case() {
    let list = vec![
        cookie("api.example.com", "a"),
        cookie("api.example.com", "b"),
        cookie("other.org", "c"),
    ];
    let all = groups(&list, "");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].domain, "api.example.com");
    assert_eq!(all[0].cookies.len(), 2);
    assert_eq!(groups(&list, "EXAMPLE").len(), 1);
    assert!(groups(&list, "nothing").is_empty());
    assert_eq!(count_label(1), "(1 cookie)");
    assert_eq!(count_label(3), "(3 cookies)");
    assert_eq!(expires_label(None), "Session");
}

#[test]
fn the_form_validates_like_bruno() {
    let mut form = Modify::new(None, None);
    assert_eq!(form.title(), "Add Cookie");
    assert_eq!(form.path, "/");
    let errors: Vec<_> = form
        .errors(SystemTime::now())
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    assert_eq!(
        errors,
        ["Domain is required", "Key is required", "Value is required"]
    );
    form.domain = "example.com".into();
    form.key = "k".into();
    form.value = "v".into();
    form.expires = "2000-01-01T00:00".into();
    assert_eq!(
        form.errors(SystemTime::now()),
        [("expires", "Expiration date must be in the future")]
    );
    form.expires = "not a date".into();
    assert!(form.errors(SystemTime::now()).is_empty());
    let prefilled = Modify::new(Some("api.test"), None);
    assert_eq!(prefilled.domain, "api.test");
}

#[test]
fn add_edit_delete_through_the_session_client() {
    let client = Client::try_new().unwrap();
    let mut form = Modify::new(Some("example.com"), None);
    form.key = "sid".into();
    form.value = "one".into();
    form.secure = true;
    assert_eq!(form.save(&client), Ok("Cookie added successfully"));
    let stored = client.cookies();
    assert_eq!(stored.len(), 1);
    assert!(stored[0].secure);
    let mut edit = Modify::new(Some("example.com"), Some(&stored[0]));
    assert_eq!(edit.title(), "Modify Cookie");
    edit.value = "two".into();
    // Key, path and domain of an existing cookie cannot change.
    edit.raw = "renamed=three; Path=/x; Domain=other.org".into();
    edit.raw_mode = true;
    assert_eq!(edit.save(&client), Ok("Cookie modified successfully"));
    let stored = client.cookies();
    assert_eq!(stored.len(), 1);
    assert_eq!(
        (stored[0].name.as_str(), stored[0].value.as_str()),
        ("sid", "three")
    );
    assert_eq!(stored[0].path, "/");
    // An invalid raw string is refused with Bruno's message.
    edit.raw = "garbage".into();
    assert_eq!(
        edit.save(&client),
        Err("Please enter a valid cookie string".into())
    );
    assert!(client.remove_cookie("example.com", "/", "sid"));
    assert!(client.cookies().is_empty());
}

#[test]
fn raw_mode_round_trips_the_form() {
    let mut form = Modify::new(Some("example.com"), None);
    form.key = "k".into();
    form.value = "v".into();
    form.http_only = true;
    let later = SystemTime::now() + Duration::from_secs(86_400 * 3);
    form.expires = bruno_http::clock::datetime_local(&bruno_http::clock::local(later));
    form.toggle_raw();
    assert!(form.raw_mode);
    assert!(form.raw.starts_with("k=v; Expires="), "{}", form.raw);
    assert!(form.raw.ends_with("; Domain=example.com; Path=/; HttpOnly"));
    form.raw = "k=changed; Path=/api; Secure".into();
    form.toggle_raw();
    assert!(!form.raw_mode);
    assert_eq!(form.value, "changed");
    assert_eq!(form.path, "/api");
    assert!(form.secure && !form.http_only);
    assert!(form.expires.is_empty());
}

#[test]
fn the_manager_draws_empty_and_filled() {
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let client = Client::try_new().unwrap();
    let mut toasts = Toasts::default();
    let mut manager = Manager::default();
    for _ in 0..2 {
        let _ = ctx.run(Default::default(), |ctx| {
            assert!(manager.show(ctx, &client, &mut toasts));
        });
    }
    client
        .put_cookie(&CookieInput {
            domain: "example.com".into(),
            path: "/".into(),
            name: "名前".into(),
            value: "値".repeat(300),
            ..Default::default()
        })
        .unwrap();
    manager.refresh(&client, true);
    manager.modify = Some(Modify::new(Some("example.com"), None));
    manager.delete = Some(("example.com".into(), "/".into(), "名前".into()));
    for _ in 0..2 {
        let _ = ctx.run(Default::default(), |ctx| {
            manager.show(ctx, &client, &mut toasts);
        });
    }
    manager.search = "zzz".into();
    let _ = ctx.run(Default::default(), |ctx| {
        manager.show(ctx, &client, &mut toasts);
    });
}
