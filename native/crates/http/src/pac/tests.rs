use super::*;
use crate::{Client, Request};

// Pin UTC to Thursday February 29, 2024 at 23:59:30. The synthetic local
// calendar is one hour ahead so tests never depend on the machine's zone.
fn check(expressions: &[&str]) {
    let url = Url::parse("http://localhost:8080/demo").unwrap();
    let script = format!(
        r#"
        Date = class extends Date {{
            constructor() {{ super('2024-02-29T23:59:30Z'); }}
            getDay() {{ return 5; }}
            getDate() {{ return 1; }}
            getMonth() {{ return 2; }}
            getFullYear() {{ return 2024; }}
            getHours() {{ return 0; }}
            getMinutes() {{ return 59; }}
            getSeconds() {{ return 30; }}
        }};
        function FindProxyForURL(url, host) {{
            return JSON.stringify([{}]);
        }}
    "#,
        expressions.join(",")
    );
    let values: Vec<bool> = serde_json::from_str(&evaluate(&script, &url).unwrap()).unwrap();
    assert_eq!(values.len(), expressions.len());
    for (expression, value) in expressions.iter().zip(values) {
        assert!(value, "{expression}");
    }
}

#[test]
fn pac_dns_is_destination_scoped_and_networks_use_resolved_ipv4() {
    check(&[
        "dnsResolve(host) === '127.0.0.1'",
        "isResolvable('LOCALHOST.')",
        "dnsResolve('192.0.2.3') === '192.0.2.3'",
        "isInNet(host, '127.0.0.0', '255.0.0.0')",
        "!isInNet(host, '127.0.0.2', '255.255.255.255')",
        "isInNet('192.0.2.129', '192.0.2.128', '255.255.255.128')",
        "myIpAddress() === '127.0.0.1'",
        "dnsResolve('other.invalid') === null",
        "!isResolvable('other.invalid')",
        "!isInNet('other.invalid', '0.0.0.0', '0.0.0.0')",
        "!isInNet(host, '127.0.0.256', '255.0.0.0')",
        "!isInNet(host, '127.0.0.0', '255.0.0')",
        "!isResolvable('::1')",
        "typeof require === 'undefined' && typeof fetch === 'undefined'",
    ]);
}

#[test]
fn pac_only_permits_the_exact_destination_and_caches_result_per_invocation() {
    let url = Url::parse("https://api.example.test/").unwrap();
    let target = Destination::new(&url);
    assert_eq!(target.resolve("api.example.test.other"), None);
    assert_eq!(target.resolve("example.test"), None);
    assert!(target.lookup.get().is_none());
    // Inject the OS answer without starting a DNS query.
    let ip = Ipv4Addr::new(192, 0, 2, 7);
    target.lookup.set(Ok((Some(ip), Duration::ZERO))).unwrap();
    assert_eq!(target.resolve("API.EXAMPLE.TEST."), Some(ip));
    assert_eq!(target.resolve("api.example.test"), Some(ip));
    assert_eq!(target.resolve("another.test"), None);
    let failed = Destination::new(&url);
    failed.lookup.set(Err(())).unwrap();
    assert!(failed.expired());
}

#[test]
fn pac_weekday_and_clock_ranges_use_inclusive_precision_and_wrap() {
    check(&[
        "weekdayRange('FRI')",
        "weekdayRange('THU', 'GMT')",
        "weekdayRange('FRI', 'MON')",
        "!weekdayRange('SAT', 'WED', 'GMT')",
        "!weekdayRange('BAD')",
        "timeRange(0)",
        "timeRange(23, 'GMT')",
        "timeRange(22, 1)",
        "timeRange(23, 0, 'GMT')",
        "timeRange(23, 59, 0, 59)",
        "timeRange(23, 59, 23, 59, 'GMT')",
        "timeRange(23, 59, 30, 0, 0, 0, 'GMT')",
        "!timeRange(0, 59, 31, 1, 0, 0)",
        "!timeRange(0, 24)",
        "!timeRange(0, 0, 1, 60)",
        "!timeRange(0, 59, 30)",
    ]);
}

#[test]
fn pac_date_overloads_include_leap_days_and_year_boundaries() {
    check(&[
        "dateRange(1)",
        "dateRange('MAR')",
        "dateRange('FEB', 'GMT')",
        "dateRange(2024)",
        "dateRange(29, 'GMT')",
        "dateRange(28, 3)",
        "dateRange('DEC', 'MAR')",
        "dateRange(2023, 2024)",
        "dateRange(31, 'DEC', 1, 'MAR')",
        "dateRange('DEC', 2023, 'FEB', 2024, 'GMT')",
        "dateRange(29, 'FEB', 2024, 29, 'FEB', 2024, 'GMT')",
        "!dateRange(29, 'FEB', 2023, 1, 'MAR', 2024)",
        "!dateRange(31, 'APR', 1, 'MAR')",
        "!dateRange(1, 'MAR')",
        "!dateRange(32)",
        "!dateRange('JAN', 2025, 'DEC', 2024)",
        "!dateRange('DEC', 2023, 'FEB', 2024)",
    ]);
}

#[tokio::test]
async fn pac_loop_is_interruptible_and_request_cancellation_still_wins() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("loop.pac");
    std::fs::write(
        &file,
        "function FindProxyForURL(url, host) { while (true) { dnsResolve(host); } }",
    )
    .unwrap();
    let client = Client::with_network(Network {
        proxy: Proxy::pac(file.to_str().unwrap()).unwrap(),
        ..Network::default()
    })
    .unwrap();
    let request = Request {
        url: "http://localhost/".into(),
        ..Request::default()
    };
    let cancel = request.cancel.clone();
    let operation = client.execute(request);
    tokio::pin!(operation);
    tokio::select! {
        result = &mut operation => panic!("unexpected PAC completion: {result:?}"),
        _ = tokio::time::sleep(Duration::from_millis(5)) => cancel.cancel(),
    }
    assert!(matches!(operation.await, Err(Error::Cancelled)));
    let url = Url::parse("http://localhost/").unwrap();
    let result = tokio::time::timeout(Duration::from_secs(2), client.for_url(&url))
        .await
        .unwrap();
    assert!(matches!(result, Err(Error::Network(_))));
}
