//! QA B6b: the response pane's alerts against Bruno's
//! useResponsePaneErrors, ResponseAlertsSection and the collections slice
//! (responseCleared, dismissUnresolvedVariables, initRunRequestEvent).
use super::super::{Outcome, Viewer};
use super::*;

fn outcome() -> Outcome {
    Outcome {
        exchanges: Vec::new(),
        unresolved: vec!["token".into()],
        errors: vec![PaneError::script("post-response", "boom")],
    }
}

/// A new send replaces the errors and names and reopens what the last one
/// closed or dismissed (initRunRequestEvent clears both, and the card's
/// closed state is keyed by the send).
#[test]
fn each_send_starts_the_alerts_over() {
    let mut viewer = Viewer::default();
    viewer.on_outcome(&outcome());
    viewer.alerts.closed = true;
    viewer.alerts.dismissed = true;
    viewer.alerts.full_pane = true;
    viewer.on_outcome(&outcome());
    assert!(!viewer.alerts.closed && !viewer.alerts.dismissed && !viewer.alerts.full_pane);
    viewer.on_outcome(&Outcome::default());
    assert!(!viewer.alerts.has_errors() && viewer.alerts.unresolved.is_empty());
}

/// A closed card never fills the pane, and the notice hides only while
/// the card fills it.
#[test]
fn full_pane_needs_an_open_card() {
    let mut alerts = Alerts::default();
    alerts.set(outcome().errors, vec!["a".into()]);
    alerts.full_pane = true;
    assert!(alerts.full_pane(true));
    alerts.closed = true;
    assert!(!alerts.full_pane(true));
    // No errors: nothing is closed or full, whatever the flags say.
    let empty = Alerts {
        full_pane: true,
        closed: true,
        ..Alerts::default()
    };
    assert!(!empty.full_pane(true) && !empty.card_closed(false));
}

/// responseCleared sets item.unresolvedVariables to null, so "Clear
/// response" removes the notice (the timeline, and with it the pane,
/// stays).
#[test]
fn clearing_the_response_drops_the_unresolved_notice() {
    let mut viewer = Viewer::default();
    viewer.on_outcome(&outcome());
    viewer.clear();
    assert!(viewer.alerts.unresolved.is_empty());
}

/// The runner shows each result's own alerts; one without a trace shows
/// none.
#[test]
fn runner_results_carry_their_own_alerts() {
    let mut viewer = Viewer::for_runner();
    viewer.show_result(Some(&outcome()));
    assert!(viewer.alerts.has_errors());
    assert_eq!(viewer.alerts.unresolved, ["token"]);
    viewer.show_result(None);
    assert!(!viewer.alerts.has_errors() && viewer.alerts.unresolved.is_empty());
}
