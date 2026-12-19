//! B8: the Digest, NTLM, WSSE, AWS Sig v4 and Akamai EdgeGrid forms drawn
//! headless.
use super::*;
use eframe::egui::{epaint::Shape, Context, RawInput};

fn texts(shapes: &[epaint::ClippedShape]) -> Vec<String> {
    fn walk(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => out.push(text.galley.text().to_owned()),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

fn draw(req: &mut Request) -> (bool, Vec<String>) {
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut changed = false;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 700.))),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let form = logic::signed_auth_form(&req.auth_type).unwrap();
            changed = signed_auth_panel(ui, req, form);
        });
    });
    (changed, texts(&output.shapes))
}

fn request(mode: &str, values: &[(&str, &str)]) -> Request {
    Request {
        url: "https://api.example/x".into(),
        auth_type: mode.into(),
        auth: values
            .iter()
            .map(|(name, value)| Field {
                name: (*name).into(),
                value: (*value).into(),
                enabled: true,
                ..Field::default()
            })
            .collect(),
        ..Request::default()
    }
}

#[test]
fn each_form_shows_bruno_labels_and_masks_secrets() {
    let cases: [(&str, &[&str]); 5] = [
        ("digest", &["Username", "Password"]),
        ("wsse", &["Username", "Password"]),
        ("ntlm", &["Username", "Password", "Domain"]),
        (
            "awsv4",
            &[
                "Access Key ID",
                "Secret Access Key",
                "Session Token",
                "Service",
                "Region",
                "Profile Name",
            ],
        ),
        (
            "akamai-edgegrid",
            &[
                "Access Token",
                "Client Token",
                "Client Secret",
                "Advanced Settings",
                "Base URL",
                "Nonce",
                "Timestamp",
                "Headers to Sign",
                "Max Body Size",
            ],
        ),
    ];
    for (mode, labels) in cases {
        let values: Vec<(&str, &str)> = bruno_files::auth_fields(mode)
            .iter()
            .map(|name| (*name, "s3cret-value"))
            .collect();
        let mut req = request(mode, &values);
        let before = req.clone();
        let (changed, shown) = draw(&mut req);
        assert!(!changed && req == before, "{mode}: drawing changes nothing");
        for label in labels {
            assert!(
                shown.iter().any(|t| t == label),
                "{mode}: {label} in {shown:?}"
            );
        }
        let secrets = logic::signed_auth_form(mode)
            .unwrap()
            .iter()
            .filter(|f| f.secret)
            .count();
        let plain = labels.len() - secrets - usize::from(mode == "akamai-edgegrid");
        // Only the plain fields show their value; secrets stay masked.
        assert_eq!(
            shown.iter().filter(|t| t.contains("s3cret-value")).count(),
            plain,
            "{mode}: {shown:?}"
        );
    }
}

#[test]
fn missing_fields_show_empty_and_base_url_hints_the_request_url() {
    // A YAML file may omit fields; the form still lists every one.
    let mut req = request("akamai-edgegrid", &[("accessToken", "a")]);
    let (changed, shown) = draw(&mut req);
    assert!(!changed);
    assert_eq!(
        req.auth.len(),
        1,
        "nothing is added until a field is edited"
    );
    assert!(
        shown.iter().any(|t| t == "https://api.example/x"),
        "{shown:?}"
    );
    let mut req = request("ntlm", &[]);
    let (_, shown) = draw(&mut req);
    assert!(shown.iter().any(|t| t == "Domain"));
    assert!(req.auth.is_empty());
}
