//! QA B9: a request without its own timeout takes Preferences > General's
//! "Request Timeout (ms)" (Bruno's `getRequestTimeout`), 0 waiting for ever.
use super::*;
use std::time::Duration;

#[test]
fn a_request_without_its_own_timeout_takes_the_preferences_one() {
    let mut req = Request::default();
    assert_eq!(req.settings.timeout_ms, None);
    assert_eq!(
        transport(&req).timeout,
        Duration::from_millis(crate::network::inherited_timeout_ms())
    );
    req.settings.timeout_ms = Some(250);
    assert_eq!(transport(&req).timeout, Duration::from_millis(250));
    req.settings.timeout_ms = Some(0);
    assert!(transport(&req).timeout.is_zero());
    req.settings.timeout_ms = Some(u64::MAX);
    assert_eq!(transport(&req).timeout, Duration::from_millis(u64::MAX));
}
