// QA for batch B7a: Bruno's dynamic `{{$…}}` variables, checked against
// packages/bruno-common/src/utils/faker-functions.ts (names, value shapes,
// its own faker-functions.spec.ts patterns) and interpolate/index.ts
// (when values are generated and how they meet ordinary variables).
use bruno_http::dynamic::{generate, is_dynamic, is_time_based, iso_time, NAMES};
use bruno_http::{interpolate, interpolate_json, unresolved};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `Object.keys(mockDataFunctions)`, copied from faker-functions.ts.
const JS_NAMES: &[&str] = &[
    "guid",
    "timestamp",
    "isoTimestamp",
    "randomUUID",
    "randomNanoId",
    "randomAlphaNumeric",
    "randomBoolean",
    "randomInt",
    "randomColor",
    "randomHexColor",
    "randomAbbreviation",
    "randomIP",
    "randomIPV4",
    "randomIPV6",
    "randomMACAddress",
    "randomPassword",
    "randomLocale",
    "randomUserAgent",
    "randomProtocol",
    "randomSemver",
    "randomFirstName",
    "randomLastName",
    "randomFullName",
    "randomNamePrefix",
    "randomNameSuffix",
    "randomJobArea",
    "randomJobDescriptor",
    "randomJobTitle",
    "randomJobType",
    "randomPhoneNumber",
    "randomPhoneNumberExt",
    "randomCity",
    "randomStreetName",
    "randomStreetAddress",
    "randomCountry",
    "randomCountryCode",
    "randomLatitude",
    "randomLongitude",
    "randomAvatarImage",
    "randomImageUrl",
    "randomAbstractImage",
    "randomAnimalsImage",
    "randomBusinessImage",
    "randomCatsImage",
    "randomCityImage",
    "randomFoodImage",
    "randomNightlifeImage",
    "randomFashionImage",
    "randomPeopleImage",
    "randomNatureImage",
    "randomSportsImage",
    "randomTransportImage",
    "randomImageDataUri",
    "randomBankAccount",
    "randomBankAccountName",
    "randomCreditCardMask",
    "randomBankAccountBic",
    "randomBankAccountIban",
    "randomTransactionType",
    "randomCurrencyCode",
    "randomCurrencyName",
    "randomCurrencySymbol",
    "randomBitcoin",
    "randomCompanyName",
    "randomCompanySuffix",
    "randomBs",
    "randomBsAdjective",
    "randomBsBuzz",
    "randomBsNoun",
    "randomCatchPhrase",
    "randomCatchPhraseAdjective",
    "randomCatchPhraseDescriptor",
    "randomCatchPhraseNoun",
    "randomDatabaseColumn",
    "randomDatabaseType",
    "randomDatabaseCollation",
    "randomDatabaseEngine",
    "randomDateFuture",
    "randomDatePast",
    "randomDateRecent",
    "randomWeekday",
    "randomMonth",
    "randomDomainName",
    "randomDomainSuffix",
    "randomDomainWord",
    "randomEmail",
    "randomExampleEmail",
    "randomUserName",
    "randomUrl",
    "randomFileName",
    "randomFileType",
    "randomFileExt",
    "randomCommonFileName",
    "randomCommonFileType",
    "randomCommonFileExt",
    "randomFilePath",
    "randomDirectoryPath",
    "randomMimeType",
    "randomPrice",
    "randomProduct",
    "randomProductAdjective",
    "randomProductMaterial",
    "randomProductName",
    "randomDepartment",
    "randomNoun",
    "randomVerb",
    "randomIngverb",
    "randomAdjective",
    "randomWord",
    "randomWords",
    "randomPhrase",
    "randomLoremWord",
    "randomLoremWords",
    "randomLoremSentence",
    "randomLoremSentences",
    "randomLoremParagraph",
    "randomLoremParagraphs",
    "randomLoremText",
    "randomLoremSlug",
    "randomLoremLines",
];

const ROUNDS: usize = 300;

#[test]
fn names_equal_the_js_list_in_order() {
    assert_eq!(NAMES, JS_NAMES);
    for name in JS_NAMES {
        assert!(is_dynamic(name), "{name}");
        assert!(generate(name).is_some(), "{name}");
    }
    // Case matters, as with a JS object key.
    assert!(!is_dynamic("GUID") && !is_dynamic("randomint"));
    assert!(generate("randomint").is_none());
    // Inherited JS object keys are no dynamic variables either.
    assert!(!is_dynamic("toString") && !is_dynamic("constructor"));
    let time: Vec<&str> = NAMES.iter().copied().filter(|n| is_time_based(n)).collect();
    assert_eq!(time, ["timestamp", "isoTimestamp"]);
}

// Character classes of the JS spec's patterns (`\w` is ASCII in JS).
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn all(s: &str, f: impl Fn(char) -> bool) -> bool {
    !s.is_empty() && s.chars().all(f)
}
fn hex_lower(s: &str) -> bool {
    all(s, |c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

fn uuid_shape(v: &str) -> bool {
    let parts: Vec<&str> = v.split('-').collect();
    parts.len() == 5
        && parts.iter().map(|p| p.len()).collect::<Vec<_>>() == [8, 4, 4, 4, 12]
        && parts.iter().all(|p| hex_lower(p))
}
fn ipv4_shape(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| (1..=3).contains(&p.len()) && all(p, |c| c.is_ascii_digit()))
}
/// `/^([\da-f]{1,4}:){7}[\da-f]{1,4}$/`
fn ipv6_shape(v: &str) -> bool {
    let parts: Vec<&str> = v.split(':').collect();
    parts.len() == 8 && parts.iter().all(|p| p.len() <= 4 && hex_lower(p))
}

/// faker-functions.spec.ts's patterns for the values whose pattern says
/// more than "not empty".
fn spec_check(name: &str, v: &str) -> bool {
    match name {
        "guid" | "randomUUID" => uuid_shape(v),
        "randomNanoId" => v.chars().count() >= 21 && all(v, |c| word(c) || c == '-'),
        "randomAlphaNumeric" => v.chars().count() == 1 && all(v, word),
        "randomBoolean" => v == "true" || v == "false",
        "randomInt" => {
            v.parse::<u32>().is_ok_and(|n| n <= 1000) && v == v.parse::<u32>().unwrap().to_string()
        }
        "randomColor" => all(v, |c| word(c) || c.is_whitespace()),
        "randomHexColor" => v.len() == 7 && v.starts_with('#') && hex_lower(&v[1..]),
        "randomAbbreviation" => (2..=6).contains(&v.len()) && all(v, word),
        "randomIP" => ipv4_shape(v) || ipv6_shape(v),
        "randomIPV4" => ipv4_shape(v),
        "randomIPV6" => ipv6_shape(v),
        "randomMACAddress" => {
            let parts: Vec<&str> = v.split(':').collect();
            parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && hex_lower(p))
        }
        "randomPassword" => v.len() >= 8 && all(v, word),
        "randomLocale" => v.len() == 2 && all(v, |c| c.is_ascii_uppercase()),
        "randomUserAgent" => all(v, |c| {
            word(c) || c.is_whitespace() || "/.()+-;:_,".contains(c)
        }),
        "randomProtocol" => matches!(v, "http" | "https" | "ftp" | "ftps"),
        "randomSemver" => {
            let parts: Vec<&str> = v.split('.').collect();
            parts.len() == 3 && parts.iter().all(|p| all(p, |c| c.is_ascii_digit()))
        }
        "randomEmail" => {
            // /^[\w_.\-]+@[\w]+\.[a-z]+$/
            let Some((local, domain)) = v.split_once('@') else {
                return false;
            };
            let Some((host, tld)) = domain.split_once('.') else {
                return false;
            };
            all(local, |c| word(c) || c == '.' || c == '-')
                && all(host, word)
                && all(tld, |c| c.is_ascii_lowercase())
        }
        "randomExampleEmail" => {
            let Some((local, domain)) = v.split_once('@') else {
                return false;
            };
            all(local, |c| word(c) || c == '.' || c == '-')
                && domain
                    .strip_prefix("example.")
                    .is_some_and(|t| all(t, |c| c.is_ascii_lowercase()))
        }
        "randomUserName" => all(v, |c| word(c) || c == '.' || c == '-'),
        "randomUrl" => {
            // /^https:\/\/[\w\-]+\.[a-z]+\/?$/
            let Some(rest) = v.strip_prefix("https://") else {
                return false;
            };
            let rest = rest.strip_suffix('/').unwrap_or(rest);
            let Some((host, tld)) = rest.split_once('.') else {
                return false;
            };
            all(host, |c| word(c) || c == '-') && all(tld, |c| c.is_ascii_lowercase())
        }
        "randomFileName" | "randomCommonFileName" => {
            let Some((stem, ext)) = v.split_once('.') else {
                return false;
            };
            all(stem, word) && all(ext, word)
        }
        "randomFileType" | "randomCommonFileType" => all(v, word),
        "randomFileExt" | "randomCommonFileExt" => all(v, word),
        "randomDirectoryPath" => {
            v.starts_with('/') && all(&v[1..], |c| word(c) || "-+/".contains(c))
        }
        "randomMimeType" => {
            let Some((top, sub)) = v.split_once('/') else {
                return false;
            };
            all(top, word) && all(sub, |c| word(c) || "-+.".contains(c))
        }
        "randomPrice" => {
            let Some((int, dec)) = v.split_once('.') else {
                return false;
            };
            all(int, |c| c.is_ascii_digit()) && dec.len() == 2 && all(dec, |c| c.is_ascii_digit())
        }
        _ => !v.is_empty(),
    }
}

#[test]
fn every_value_matches_the_js_spec_patterns() {
    for name in NAMES {
        for _ in 0..ROUNDS {
            let v = generate(name).unwrap();
            assert!(spec_check(name, &v), "{name}: {v:?}");
        }
    }
}

#[test]
fn uuids_are_version_4_with_the_rfc_variant() {
    let mut seen = std::collections::HashSet::new();
    for name in ["guid", "randomUUID"] {
        for _ in 0..ROUNDS {
            let v = generate(name).unwrap();
            assert_eq!(&v[14..15], "4", "{v}");
            assert!(matches!(&v[19..20], "8" | "9" | "a" | "b"), "{v}");
            assert!(seen.insert(v), "uuids repeat");
        }
    }
}

#[test]
fn timestamp_is_whole_seconds_and_iso_has_milliseconds() {
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let ts: u64 = generate("timestamp").unwrap().parse().unwrap();
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    // Math.floor(Date.now() / 1000): seconds, never milliseconds.
    assert!((before..=after).contains(&ts), "{ts}");
    assert_eq!(generate("timestamp").unwrap().len(), 10);
    let iso = generate("isoTimestamp").unwrap();
    // YYYY-MM-DDTHH:mm:ss.sssZ
    let b = iso.as_bytes();
    assert_eq!(b.len(), 24, "{iso}");
    for (i, c) in b.iter().enumerate() {
        match i {
            4 | 7 => assert_eq!(*c, b'-'),
            10 => assert_eq!(*c, b'T'),
            13 | 16 => assert_eq!(*c, b':'),
            19 => assert_eq!(*c, b'.'),
            23 => assert_eq!(*c, b'Z'),
            _ => assert!(c.is_ascii_digit(), "{iso}"),
        }
    }
    let now = iso_time(SystemTime::now());
    assert_eq!(&iso[..15], &now[..15], "same minute-ish: {iso} vs {now}");
    // Date.prototype.toISOString of known instants.
    assert_eq!(
        iso_time(UNIX_EPOCH + Duration::from_millis(1_704_067_200_000)),
        "2024-01-01T00:00:00.000Z"
    );
    assert_eq!(
        iso_time(UNIX_EPOCH + Duration::from_millis(253_402_300_799_999)),
        "9999-12-31T23:59:59.999Z"
    );
    assert_eq!(
        iso_time(UNIX_EPOCH + Duration::from_millis(4_107_542_400_000)),
        "2100-03-01T00:00:00.000Z",
        "2100 is no leap year"
    );
}

#[test]
fn random_int_covers_zero_to_one_thousand() {
    let (mut lo, mut hi) = (u32::MAX, 0);
    for _ in 0..30_000 {
        let n: u32 = generate("randomInt").unwrap().parse().unwrap();
        lo = lo.min(n);
        hi = hi.max(n);
    }
    // faker.number.int(1000): 0 ..= 1000, both ends reachable.
    assert_eq!((lo, hi), (0, 1000));
}

#[test]
fn dates_fall_in_faker_windows() {
    let now = SystemTime::now();
    let parse = |iso: &str| {
        // Compare as text: ISO strings of the same length sort by time.
        assert_eq!(iso.len(), 24, "{iso}");
        iso.to_owned()
    };
    let year = Duration::from_secs(366 * 86_400);
    let day = Duration::from_secs(86_400 + 5);
    for _ in 0..ROUNDS {
        let future = parse(&generate("randomDateFuture").unwrap());
        assert!(
            future > iso_time(now) && future <= iso_time(now + year),
            "{future}"
        );
        let past = parse(&generate("randomDatePast").unwrap());
        assert!(
            past < iso_time(SystemTime::now()) && past >= iso_time(now - year),
            "{past}"
        );
        let recent = parse(&generate("randomDateRecent").unwrap());
        assert!(recent >= iso_time(now - day), "{recent}");
    }
}

#[test]
fn lorem_lines_and_paragraphs_use_newlines_like_faker() {
    for _ in 0..ROUNDS {
        let lines = generate("randomLoremLines").unwrap();
        assert!((1..=5).contains(&lines.split('\n').count()), "{lines:?}");
        let paragraphs = generate("randomLoremParagraphs").unwrap();
        assert_eq!(paragraphs.split('\n').count(), 3, "{paragraphs:?}");
        let words = generate("randomLoremWords").unwrap();
        assert_eq!(words.split(' ').count(), 3, "{words:?}");
        let slug = generate("randomLoremSlug").unwrap();
        assert_eq!(slug.split('-').count(), 3, "{slug:?}");
        assert!(!slug.contains(' '));
    }
}

#[test]
fn latitude_and_longitude_stay_in_range_with_four_decimals() {
    for _ in 0..ROUNDS {
        for (name, limit) in [("randomLatitude", 90.0), ("randomLongitude", 180.0)] {
            let v = generate(name).unwrap();
            let n: f64 = v.parse().unwrap();
            assert!((-limit..=limit).contains(&n), "{v}");
            let decimals = v.split_once('.').map_or(0, |(_, d)| d.len());
            assert!(decimals <= 4, "{v}");
            assert!(v != "-0", "JS prints 0, not -0");
        }
    }
}

/// faker 9's `internet.ipv6()` joins eight `string.hexadecimal({ length: 4 })`
/// groups, so every group has four digits (39 characters in all).
#[test]
fn ipv6_groups_have_four_digits_like_faker() {
    for _ in 0..ROUNDS {
        let v = generate("randomIPV6").unwrap();
        assert_eq!(v.len(), 39, "{v}");
    }
}

fn vars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn every_placeholder_and_every_call_gets_a_fresh_value() {
    let none = BTreeMap::new();
    let out = interpolate("{{$guid}}|{{$guid}}|{{$randomUUID}}", &none);
    let parts: Vec<&str> = out.split('|').collect();
    assert!(parts.iter().all(|p| p.len() == 36));
    assert_ne!(parts[0], parts[1]);
    assert_ne!(parts[1], parts[2]);
    // A new interpolation (a new request) gets new values.
    assert_ne!(
        interpolate("{{$guid}}", &none),
        interpolate("{{$guid}}", &none)
    );
    // Inside text, braces and JSON around them stay as they are.
    let json = interpolate_json("{\"id\":\"{{$guid}}\",\"n\":{{$randomInt}}}", &none);
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["id"].as_str().unwrap().len(), 36);
    assert!(parsed["n"].as_u64().unwrap() <= 1000);
}

#[test]
fn unknown_dynamic_names_fall_back_to_variables_and_stay_unresolved() {
    // JS: prepareMock leaves `{{$nope}}`; the variable lookup then fills it.
    let v = vars(&[("$nope", "from-var")]);
    assert_eq!(interpolate("{{$nope}}", &v), "from-var");
    assert_eq!(interpolate("{{$nope}}", &BTreeMap::new()), "{{$nope}}");
    let mut names = Vec::new();
    unresolved(
        "{{$nope}} {{$guid}} {{$timestamp}}",
        &BTreeMap::new(),
        &mut names,
    );
    assert_eq!(names, ["$nope"]);
    // A known dynamic name wins over a variable of the same name.
    let v = vars(&[("$timestamp", "shadow")]);
    assert_ne!(interpolate("{{$timestamp}}", &v), "shadow");
    // `{{$a.b}}` and `{{$a-b}}` are no mock pattern (`\w+`), so plain lookup.
    let v = vars(&[("$a.b", "dot"), ("$a-b", "dash")]);
    assert_eq!(interpolate("{{$a.b}}|{{$a-b}}", &v), "dot|dash");
}

#[test]
fn dynamic_values_inside_variables_are_generated() {
    let v = vars(&[("id", "user-{{$randomInt}}"), ("deep", "{{id}}")]);
    let out = interpolate("{{deep}}", &v);
    let n: u32 = out.strip_prefix("user-").unwrap().parse().unwrap();
    assert!(n <= 1000);
}

/// JS `interpolate` runs `prepareMockObj` over the variables once per call,
/// so a variable whose value is `{{$guid}}` gives one value however often
/// the text refers to it (and the `results` cache repeats it).
#[test]
fn a_variable_holding_a_dynamic_value_repeats_within_one_text() {
    let v = vars(&[("id", "{{$guid}}")]);
    let out = interpolate("{{id}}/{{id}}", &v);
    let (a, b) = out.split_once('/').unwrap();
    assert_eq!(a, b);
}

/// JS `prepareMock` scans with `/\{\{\$(\w+)\}\}/g` before the variable
/// pass, so a dynamic placeholder right after an extra `{` still fills:
/// `{{{$guid}}}` becomes `{<uuid>}`.
#[test]
fn a_dynamic_placeholder_after_a_stray_brace_still_fills() {
    let out = interpolate("{{{$guid}}}", &BTreeMap::new());
    assert!(out.starts_with('{') && out.ends_with('}'), "{out}");
    assert_eq!(out.len(), 38, "{out}");
}

#[test]
fn dynamic_values_with_quotes_or_newlines_stay_valid_json() {
    let none = BTreeMap::new();
    for _ in 0..50 {
        for name in [
            "randomLoremLines",
            "randomLoremParagraphs",
            "randomPhrase",
            "randomCurrencySymbol",
        ] {
            let json = interpolate_json(&format!("{{\"v\":\"{{{{${name}}}}}\"}}"), &none);
            let parsed: serde_json::Value =
                serde_json::from_str(&json).unwrap_or_else(|e| panic!("{json}: {e}"));
            assert!(!parsed["v"].as_str().unwrap().is_empty());
        }
    }
}
