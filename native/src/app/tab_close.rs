//! Which request tabs a close command closes, which tab is active afterwards
//! and the recently closed history, as pure functions of the tab list. They
//! follow Bruno's tabs slice (`closeTabs`, `recentlyClosedTabs`).
use std::path::{Path, PathBuf};

/// Bruno keeps the 50 most recently closed tabs for reopening.
pub(super) const CLOSED_HISTORY: usize = 50;

/// The tabs a close command in the tab menu acts on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum CloseScope {
    /// The tab itself.
    This,
    /// Every tab but this one.
    Others,
    /// The tabs before this one.
    Left,
    /// The tabs after this one.
    Right,
    /// Every tab without unsaved changes.
    Saved,
    /// Every tab.
    All,
}

/// Indices of the tabs that `scope` closes when chosen on tab `index`.
/// `dirty[i]` says whether tab `i` has unsaved changes.
pub(super) fn tabs_to_close(scope: CloseScope, index: usize, dirty: &[bool]) -> Vec<usize> {
    (0..dirty.len())
        .filter(|&i| match scope {
            CloseScope::This => i == index,
            CloseScope::Others => i != index,
            CloseScope::Left => i < index,
            CloseScope::Right => i > index,
            CloseScope::Saved => !dirty[i],
            CloseScope::All => true,
        })
        .collect()
}

/// The active tab after closing the tabs at `closed` out of `count`, as an
/// index into the tabs that remain. The active tab stays active if it stays
/// open; otherwise the last remaining tab becomes active, like Bruno. `None`
/// when no tab remains.
pub(super) fn active_after_close(count: usize, active: usize, closed: &[usize]) -> Option<usize> {
    let is_closed = |i: usize| closed.contains(&i);
    let remaining = (0..count).filter(|&i| !is_closed(i)).count();
    if remaining == 0 {
        return None;
    }
    if active < count && !is_closed(active) {
        Some((0..active).filter(|&i| !is_closed(i)).count())
    } else {
        Some(remaining - 1)
    }
}

/// Push closed tabs' files onto the recently closed history (most recent
/// last). A file appears once, and only the newest 50 are kept.
pub(super) fn remember_closed<'a>(
    history: &mut Vec<PathBuf>,
    closed: impl IntoIterator<Item = &'a Path>,
) {
    for path in closed {
        history.retain(|p| p != path);
        history.push(path.to_owned());
    }
    if history.len() > CLOSED_HISTORY {
        history.drain(..history.len() - CLOSED_HISTORY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_scopes_select_the_right_tabs() {
        let dirty = [false, true, false, true, false];
        assert_eq!(tabs_to_close(CloseScope::This, 2, &dirty), [2]);
        assert_eq!(tabs_to_close(CloseScope::Others, 2, &dirty), [0, 1, 3, 4]);
        assert_eq!(tabs_to_close(CloseScope::Left, 2, &dirty), [0, 1]);
        assert_eq!(tabs_to_close(CloseScope::Right, 2, &dirty), [3, 4]);
        assert_eq!(tabs_to_close(CloseScope::Saved, 2, &dirty), [0, 2, 4]);
        assert_eq!(tabs_to_close(CloseScope::All, 2, &dirty), [0, 1, 2, 3, 4]);
        assert!(tabs_to_close(CloseScope::Left, 0, &dirty).is_empty());
        assert!(tabs_to_close(CloseScope::Right, 4, &dirty).is_empty());
        assert!(tabs_to_close(CloseScope::Others, 0, &[false]).is_empty());
        assert!(tabs_to_close(CloseScope::All, 0, &[]).is_empty());
    }

    #[test]
    fn closing_the_active_tab_activates_the_last_tab() {
        // Five tabs, the middle one active and closed: the last tab of the
        // four that remain becomes active, as in Bruno.
        assert_eq!(active_after_close(5, 2, &[2]), Some(3));
        assert_eq!(active_after_close(5, 0, &[0]), Some(3));
        assert_eq!(active_after_close(5, 4, &[4]), Some(3));
        assert_eq!(active_after_close(5, 2, &[0, 1, 2]), Some(1));
    }

    #[test]
    fn an_open_active_tab_stays_active() {
        assert_eq!(active_after_close(5, 3, &[0, 1]), Some(1));
        assert_eq!(active_after_close(5, 1, &[3, 4]), Some(1));
        assert_eq!(active_after_close(5, 2, &[0, 1, 3, 4]), Some(0));
        assert_eq!(active_after_close(1, 0, &[]), Some(0));
    }

    #[test]
    fn closing_every_tab_leaves_none_active() {
        assert_eq!(active_after_close(3, 1, &[0, 1, 2]), None);
        assert_eq!(active_after_close(0, 0, &[]), None);
    }

    #[test]
    fn closed_history_is_unique_newest_last_and_bounded() {
        let mut history = vec![PathBuf::from("a"), PathBuf::from("b")];
        remember_closed(&mut history, [Path::new("a"), Path::new("c")]);
        assert_eq!(history, [Path::new("b"), Path::new("a"), Path::new("c")]);
        let paths: Vec<PathBuf> = (0..60).map(|i| PathBuf::from(format!("r{i}"))).collect();
        remember_closed(&mut history, paths.iter().map(PathBuf::as_path));
        assert_eq!(history.len(), CLOSED_HISTORY);
        assert_eq!(history.first().unwrap(), Path::new("r10"));
        assert_eq!(history.last().unwrap(), Path::new("r59"));
    }
}
