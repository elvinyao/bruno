//! What a collection run runs, without any UI: the requests of a collection
//! with their effective tags, Bruno's include/exclude tag filter, the run
//! configuration (selection and order) and the result filters.

use crate::workspace::Tree;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Http,
    Graphql,
    WebSocket,
    Grpc,
}

/// A request of the collection as the runner lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    /// The request method, upper case; empty for WebSocket, gRPC and GraphQL.
    pub method: String,
    pub kind: Kind,
    /// The folder the request is in, relative to the collection, with `/`.
    pub folder: String,
    /// Own tags followed by the tags inherited from its folders.
    pub tags: Vec<String>,
}

impl Item {
    /// WebSocket and gRPC requests open in their own page and are not run by
    /// the collection runner.
    pub fn runnable(&self) -> bool {
        matches!(self.kind, Kind::Http | Kind::Graphql)
    }

    /// The method badge of Bruno's run configuration: GRPC, WS, GQL or the
    /// method, a method longer than five letters cut to three.
    pub fn badge(&self) -> String {
        match self.kind {
            Kind::Grpc => "GRPC".into(),
            Kind::WebSocket => "WS".into(),
            Kind::Graphql => "GQL".into(),
            Kind::Http if self.method.chars().count() > 5 => self
                .method
                .chars()
                .take(3)
                .collect::<String>()
                .to_uppercase(),
            Kind::Http => self.method.to_uppercase(),
        }
    }

    /// The name shown for a result: the folder path joined with the name.
    pub fn display_name(&self) -> String {
        if self.folder.is_empty() {
            self.name.clone()
        } else {
            format!("{}/{}", self.folder, self.name)
        }
    }
}

/// Trims, drops empties and repeats, keeping the first order.
fn normalize(tags: &[String]) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim();
        if !tag.is_empty() && !normalized.iter().any(|known| known == tag) {
            normalized.push(tag.to_owned());
        }
    }
    normalized
}

/// `getEffectiveTags`: own tags plus those of the folders above; a request
/// cannot opt out of a folder tag.
pub fn effective_tags(own: &[String], inherited: &[String]) -> Vec<String> {
    let mut effective = normalize(own);
    for tag in normalize(inherited) {
        if !effective.contains(&tag) {
            effective.push(tag);
        }
    }
    effective
}

/// The requests of the collection in run order: in every folder, its
/// subfolders first, then its requests, as Bruno sorts a recursive run. The
/// tree lists rows in that order already.
pub fn catalog(tree: &Tree, root: &Path) -> Vec<Item> {
    // The folders above the current row with their effective tags.
    let mut stack: Vec<(PathBuf, Vec<String>)> = Vec::new();
    let mut items = Vec::new();
    for row in &tree.rows {
        while stack
            .last()
            .is_some_and(|(folder, _)| !row.path.starts_with(folder))
        {
            stack.pop();
        }
        let inherited = stack
            .last()
            .map(|(_, tags)| tags.clone())
            .unwrap_or_default();
        if row.directory {
            let tags = effective_tags(&row.tags, &inherited);
            stack.push((row.path.clone(), tags));
            continue;
        }
        let kind = match row.method.as_str() {
            "WS" => Kind::WebSocket,
            "GRPC" => Kind::Grpc,
            "GQL" => Kind::Graphql,
            _ => Kind::Http,
        };
        let folder = row
            .path
            .parent()
            .and_then(|parent| parent.strip_prefix(root).ok())
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        items.push(Item {
            path: row.path.clone(),
            name: row.title.clone(),
            method: if kind == Kind::Http {
                row.method.clone()
            } else {
                String::new()
            },
            kind,
            folder,
            tags: effective_tags(&row.tags, &inherited),
        });
    }
    items
}

/// The run's tag filter, `runnerTags` in Bruno, kept per collection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Include,
    Exclude,
}

impl Tags {
    pub fn is_empty(&self) -> bool {
        self.include.is_empty() && self.exclude.is_empty()
    }

    /// `isRequestTagsIncluded`: at least one included tag, when any are
    /// given, and no excluded tag.
    pub fn admits(&self, tags: &[String]) -> bool {
        let included = self.include.is_empty() || tags.iter().any(|tag| self.include.contains(tag));
        let excluded =
            !self.exclude.is_empty() && tags.iter().any(|tag| self.exclude.contains(tag));
        included && !excluded
    }

    /// IncludeExcludeTags' checks after the picker's own.
    pub fn validate(&self, tag: &str, available: &[String]) -> Result<(), &'static str> {
        let tag = tag.trim();
        if !available.iter().any(|known| known == tag) {
            return Err("Tag does not exist");
        }
        if self.include.iter().any(|known| known == tag) {
            return Err("Tag is already in the include list");
        }
        if self.exclude.iter().any(|known| known == tag) {
            return Err("Tag is already in the exclude list");
        }
        Ok(())
    }

    /// Add a known tag that is in neither list; the list stays sorted.
    pub fn add(&mut self, tag: &str, side: Side, available: &[String]) -> bool {
        let tag = tag.trim();
        if tag.is_empty() || self.validate(tag, available).is_err() {
            return false;
        }
        let list = self.list(side);
        list.push(tag.to_owned());
        list.sort();
        true
    }

    pub fn remove(&mut self, tag: &str, side: Side) -> bool {
        let list = self.list(side);
        let before = list.len();
        list.retain(|known| known != tag.trim());
        list.len() != before
    }

    pub fn list(&mut self, side: Side) -> &mut Vec<String> {
        match side {
            Side::Include => &mut self.include,
            Side::Exclude => &mut self.exclude,
        }
    }

    /// Collection tags offered by either picker: in neither list.
    pub fn hints<'a>(&self, available: &'a [String]) -> Vec<&'a str> {
        available
            .iter()
            .filter(|tag| !self.include.contains(tag) && !self.exclude.contains(tag))
            .map(String::as_str)
            .collect()
    }

    /// The included tags an item carries, sorted, for its result row.
    pub fn matched(&self, tags: &[String]) -> Vec<String> {
        let mut matched: Vec<String> = tags
            .iter()
            .filter(|tag| self.include.contains(tag))
            .cloned()
            .collect();
        matched.sort();
        matched
    }
}

/// JavaScript's `\s` and `String.prototype.trim` whitespace: Rust's
/// `char::is_whitespace` adds U+0085 and leaves out U+FEFF.
pub fn js_space(c: char) -> bool {
    c == '\u{FEFF}' || (c != '\u{0085}' && c.is_whitespace())
}

/// `String.prototype.trim`.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(js_space)
}

/// TagPicker's own checks, in its order, before the list's.
pub fn check_tag(text: &str, tags: &[String]) -> Result<String, String> {
    let tag = js_trim(text);
    let word =
        |c: char| bruno_files::unicode::is_letter(c) || c.is_numeric() || c == '_' || c == '-';
    let valid = tag.chars().next().is_some_and(word)
        && tag.chars().next_back().is_some_and(word)
        && tag.chars().all(|c| word(c) || js_space(c));
    if !valid {
        return Err("Tags must only contain letters, numbers, spaces, \"-\", \"_\"".into());
    }
    if tags.iter().any(|known| known == tag) {
        return Err(format!("Tag \"{tag}\" already exists"));
    }
    Ok(tag.to_owned())
}

/// A request that cannot be selected: WebSocket, gRPC, or filtered out by
/// the run's tags.
pub fn disabled(item: &Item, tags: &Tags) -> bool {
    !item.runnable() || (!tags.is_empty() && !tags.admits(&item.tags))
}

/// Bruno's run configuration for a collection: the order of every request
/// and the selected ones in that order, and the delay as typed. Bruno keeps
/// it in its Redux store for the session, so this one lives in memory too.
#[derive(Clone, Debug, Default)]
pub struct Config {
    pub order: Vec<PathBuf>,
    /// The selected requests in configured order. Change it through the
    /// methods, which keep `chosen` in step.
    pub selected: Vec<PathBuf>,
    pub delay: String,
    /// `selected` as a set, to check a request at once.
    chosen: HashSet<PathBuf>,
    /// Requests a tag filter deselected, selected again once it lets them
    /// run.
    pending: HashSet<PathBuf>,
    /// Whether the selection or order was changed or run. Until then Bruno's
    /// `runnerConfiguration` is null and every new catalog selects all.
    touched: bool,
    /// Counts changes to `order`, so the page can keep its rows.
    revision: u64,
}

impl Config {
    /// Follow a new catalog: the saved order first, new requests after it
    /// in catalog order. An untouched configuration takes the catalog order
    /// and selects every enabled request, as Bruno does.
    pub fn sync(&mut self, items: &[Item], tags: &Tags) {
        if !self.touched {
            // Everything selected, then the tag filter applied.
            self.pending = items
                .iter()
                .filter(|item| item.runnable() && disabled(item, tags))
                .map(|item| item.path.clone())
                .collect();
            self.set_order(items.iter().map(|item| item.path.clone()).collect());
            let enabled = self.enabled(items, tags);
            self.set_selected(enabled);
            return;
        }
        let known: HashSet<&Path> = items.iter().map(|item| item.path.as_path()).collect();
        let mut order: Vec<PathBuf> = self
            .order
            .iter()
            .filter(|path| known.contains(path.as_path()))
            .cloned()
            .collect();
        let placed: HashSet<PathBuf> = order.iter().cloned().collect();
        order.extend(
            items
                .iter()
                .filter(|item| !placed.contains(&item.path))
                .map(|item| item.path.clone()),
        );
        self.set_order(order);
        self.chosen.retain(|path| known.contains(path.as_path()));
        self.follow_order();
    }

    /// The runner's "Reset": back to no configuration, as Bruno's
    /// `runnerConfiguration = null`, with every enabled request selected.
    pub fn clear(&mut self, items: &[Item], tags: &Tags) {
        *self = Self {
            revision: self.revision,
            ..Self::default()
        };
        self.sync(items, tags);
    }

    /// Mark the configuration as the user's: a run or a change to it.
    pub fn touch(&mut self) {
        self.touched = true;
    }

    /// Changes whenever the order does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn set_order(&mut self, order: Vec<PathBuf>) {
        self.order = order;
        self.revision += 1;
    }

    fn set_selected(&mut self, selected: Vec<PathBuf>) {
        self.chosen = selected.iter().cloned().collect();
        self.selected = selected;
    }

    /// The positions in `items` of the requests in configured order.
    pub fn ordered_indices(&self, items: &[Item]) -> Vec<usize> {
        let index: HashMap<&Path, usize> = items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.path.as_path(), i))
            .collect();
        self.order
            .iter()
            .filter_map(|path| index.get(path.as_path()).copied())
            .collect()
    }

    /// The requests in configured order.
    pub fn ordered<'a>(&self, items: &'a [Item]) -> Vec<&'a Item> {
        self.ordered_indices(items)
            .into_iter()
            .map(|i| &items[i])
            .collect()
    }

    fn enabled(&self, items: &[Item], tags: &Tags) -> Vec<PathBuf> {
        self.ordered(items)
            .into_iter()
            .filter(|item| !disabled(item, tags))
            .map(|item| item.path.clone())
            .collect()
    }

    pub fn enabled_count(&self, items: &[Item], tags: &Tags) -> usize {
        items.iter().filter(|item| !disabled(item, tags)).count()
    }

    pub fn is_selected(&self, path: &Path) -> bool {
        self.chosen.contains(path)
    }

    /// Put the selection in configured order, from `chosen`.
    fn follow_order(&mut self) {
        self.selected = self
            .order
            .iter()
            .filter(|path| self.chosen.contains(*path))
            .cloned()
            .collect();
    }

    /// Check or uncheck a request; a disabled one cannot change.
    pub fn toggle(&mut self, item: &Item, tags: &Tags) {
        if disabled(item, tags) {
            return;
        }
        self.touched = true;
        if self.chosen.remove(&item.path) {
            self.selected.retain(|path| path != &item.path);
        } else {
            self.chosen.insert(item.path.clone());
            self.follow_order();
        }
    }

    /// Whether "Deselect All" is offered instead of "Select All".
    pub fn all_selected(&self, items: &[Item], tags: &Tags) -> bool {
        self.selected.len() == self.enabled_count(items, tags)
    }

    /// Bruno's Select All / Deselect All.
    pub fn select_all(&mut self, items: &[Item], tags: &Tags) {
        self.touched = true;
        if self.all_selected(items, tags) {
            self.pending.clear();
            self.set_selected(Vec::new());
        } else {
            let enabled = self.enabled(items, tags);
            self.set_selected(enabled);
        }
    }

    /// "Reset selection and order": catalog order, every enabled request.
    pub fn reset(&mut self, items: &[Item], tags: &Tags) {
        self.pending.clear();
        self.set_order(items.iter().map(|item| item.path.clone()).collect());
        let enabled = self.enabled(items, tags);
        self.set_selected(enabled);
        self.touched = true;
    }

    /// Drop the dragged request before (`below` false) or after the row at
    /// `target`, as Bruno's drop handler computes the new index.
    pub fn drop_at(&mut self, dragged: &Path, target: usize, below: bool) {
        let Some(from) = self.order.iter().position(|path| path == dragged) else {
            return;
        };
        if target >= self.order.len() || self.order[target] == dragged {
            return;
        }
        let mut to = target + usize::from(below);
        if from < to {
            to -= 1;
        }
        if from == to {
            return;
        }
        self.touched = true;
        let path = self.order.remove(from);
        self.order.insert(to, path);
        self.revision += 1;
        self.follow_order();
    }

    /// The tags changed: deselect requests they now filter out and select
    /// again those an earlier filter deselected.
    pub fn tags_changed(&mut self, items: &[Item], tags: &Tags) {
        for item in items {
            let off = disabled(item, tags);
            if off && self.chosen.remove(&item.path) {
                self.pending.insert(item.path.clone());
            } else if !off && self.pending.remove(&item.path) {
                self.chosen.insert(item.path.clone());
            }
        }
        self.follow_order();
    }
}

/// Which requests a run covers: a folder, or the whole collection, with or
/// without its subfolders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub folder: Option<PathBuf>,
    pub recursive: bool,
}

/// The requests a run sends, as Bruno's `run-collection-folder`: the scope's
/// requests in catalog order, filtered by the tags, then, given a
/// selection, only the selected requests in their selected order.
/// WebSocket and gRPC requests stay in; the run records them as skipped.
pub fn queue<'a>(
    items: &'a [Item],
    scope: &Scope,
    tags: &Tags,
    selected: Option<&[PathBuf]>,
) -> Vec<&'a Item> {
    let mut queue: Vec<&Item> = items
        .iter()
        .filter(|item| match (&scope.folder, scope.recursive) {
            (Some(folder), true) => item.path.starts_with(folder),
            (Some(folder), false) => item.path.parent() == Some(folder.as_path()),
            (None, true) => true,
            (None, false) => item.folder.is_empty(),
        })
        .filter(|item| tags.is_empty() || tags.admits(&item.tags))
        .collect();
    if let Some(selected) = selected.filter(|selected| !selected.is_empty()) {
        let rank: HashMap<&Path, usize> = selected
            .iter()
            .enumerate()
            .map(|(i, path)| (path.as_path(), i))
            .collect();
        queue.retain(|item| rank.contains_key(item.path.as_path()));
        queue.sort_by_key(|item| rank[item.path.as_path()]);
    }
    queue
}

/// `getRequestItemsForCollectionRun`'s count: the HTTP and GraphQL requests
/// a folder run would send.
pub fn runnable_count(items: &[Item], scope: &Scope, tags: &Tags) -> usize {
    queue(items, scope, tags, None)
        .into_iter()
        .filter(|item| item.runnable())
        .count()
}

/// Where a run's request stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Waiting for the delay before it.
    Queued,
    Running,
    /// A response arrived; its tests may still have failed.
    Completed,
    /// No response: the request or its pre-request script failed.
    Error(String),
    Skipped(String),
}

/// The pass or fail of a request's results, enough to filter them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub status: Status,
    /// Whether any test, assertion or script test failed.
    pub tests_failed: bool,
}

impl Verdict {
    /// `allTestsPassed`.
    pub fn passed(&self) -> bool {
        self.status == Status::Completed && !self.tests_failed
    }
    /// `anyTestFailed`.
    pub fn failed(&self) -> bool {
        matches!(self.status, Status::Error(_))
            || (self.status == Status::Completed && self.tests_failed)
    }
    pub fn skipped(&self) -> bool {
        matches!(self.status, Status::Skipped(_))
    }
    pub fn pending(&self) -> bool {
        matches!(self.status, Status::Queued | Status::Running)
    }
}

/// The results' "Filter by:" choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Passed,
    Failed,
    Skipped,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Passed, Filter::Failed, Filter::Skipped];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Passed => "Passed",
            Filter::Failed => "Failed",
            Filter::Skipped => "Skipped",
        }
    }

    pub fn shows(self, verdict: &Verdict) -> bool {
        match self {
            Filter::All => true,
            Filter::Passed => verdict.passed(),
            Filter::Failed => verdict.failed(),
            Filter::Skipped => verdict.skipped(),
        }
    }

    /// Whether a test row with this outcome is listed under the item.
    pub fn shows_test(self, passed: bool) -> bool {
        match self {
            Filter::Passed => passed,
            Filter::Failed => !passed,
            Filter::All | Filter::Skipped => true,
        }
    }

    pub fn count<'a>(self, verdicts: impl IntoIterator<Item = &'a Verdict>) -> usize {
        verdicts.into_iter().filter(|v| self.shows(v)).count()
    }
}

/// The delay as Bruno reads the typed text, `Number(delay)`: anything that
/// is not a non-negative number means no delay.
pub fn delay_ms(text: &str) -> u64 {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|ms| ms.is_finite() && *ms > 0.)
        .map_or(0, |ms| ms as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, kind: Kind, tags: &[&str]) -> Item {
        let path = PathBuf::from("/c").join(path);
        let folder = Path::new(path.strip_prefix("/c").unwrap())
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        Item {
            name: path.file_stem().unwrap().to_string_lossy().into_owned(),
            path,
            method: "GET".into(),
            kind,
            folder,
            tags: tags.iter().map(|t| t.to_string()).collect(),
        }
    }

    fn tags(include: &[&str], exclude: &[&str]) -> Tags {
        Tags {
            include: include.iter().map(|t| t.to_string()).collect(),
            exclude: exclude.iter().map(|t| t.to_string()).collect(),
        }
    }

    fn names(items: &[&Item]) -> Vec<String> {
        items.iter().map(|item| item.name.clone()).collect()
    }

    #[test]
    fn tag_filter_matches_bruno_and_the_cli() {
        let t = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(tags(&[], &[]).admits(&t(&[])));
        assert!(tags(&["smoke"], &[]).admits(&t(&["smoke", "x"])));
        assert!(!tags(&["smoke"], &[]).admits(&t(&["x"])));
        assert!(!tags(&["smoke"], &[]).admits(&t(&[])));
        assert!(tags(&[], &["wip"]).admits(&t(&["smoke"])));
        assert!(!tags(&[], &["wip"]).admits(&t(&["smoke", "wip"])));
        assert!(!tags(&["smoke"], &["wip"]).admits(&t(&["smoke", "wip"])));
        assert!(tags(&["a", "b"], &["c"]).admits(&t(&["b"])));
    }

    #[test]
    fn effective_tags_put_own_first_and_drop_repeats() {
        let own = vec![" a ".to_string(), "b".into(), "a".into(), "".into()];
        let inherited = vec!["b".to_string(), "c".into()];
        assert_eq!(effective_tags(&own, &inherited), ["a", "b", "c"]);
    }

    #[test]
    fn tag_lists_validate_like_include_exclude_tags() {
        let available: Vec<String> = ["alpha", "beta", "gamma"].map(String::from).to_vec();
        let mut t = Tags::default();
        assert_eq!(t.validate("nope", &available), Err("Tag does not exist"));
        assert!(t.add("beta", Side::Include, &available));
        assert!(t.add(" alpha ", Side::Include, &available));
        assert_eq!(t.include, ["alpha", "beta"]);
        assert_eq!(
            t.validate("beta", &available),
            Err("Tag is already in the include list")
        );
        assert!(t.add("gamma", Side::Exclude, &available));
        assert_eq!(
            t.validate("gamma", &available),
            Err("Tag is already in the exclude list")
        );
        assert!(!t.add("gamma", Side::Include, &available));
        assert_eq!(t.hints(&available), Vec::<&str>::new());
        assert!(t.remove("alpha", Side::Include));
        assert!(!t.remove("alpha", Side::Include));
        assert_eq!(t.hints(&available), ["alpha"]);
        assert_eq!(
            t.matched(&["gamma".into(), "beta".into(), "zz".into()]),
            ["beta"]
        );
        assert_eq!(check_tag(" a b ", &[]).as_deref(), Ok("a b"));
        assert_eq!(
            check_tag("a!", &[]).unwrap_err(),
            "Tags must only contain letters, numbers, spaces, \"-\", \"_\""
        );
        assert_eq!(
            check_tag("x", &["x".into()]).unwrap_err(),
            "Tag \"x\" already exists"
        );
    }

    #[test]
    fn catalog_lists_requests_with_inherited_folder_tags() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::create_dir_all(root.join("users/admin"))?;
        std::fs::write(
            root.join("users/folder.bru"),
            "meta {\n  name: Users\n  tags: [\n    team\n  ]\n}\n",
        )?;
        std::fs::write(
            root.join("users/admin/folder.bru"),
            "meta {\n  name: Admin\n  tags: [\n    secure\n  ]\n}\n",
        )?;
        std::fs::write(
            root.join("users/admin/get.bru"),
            "meta {\n  name: Get admin\n  seq: 1\n  tags: [\n    smoke\n    team\n  ]\n}\n\nget {\n  url: http://x\n}\n",
        )?;
        std::fs::write(
            root.join("users/list.bru"),
            "meta {\n  name: List\n  seq: 1\n}\n\npost {\n  url: http://x\n}\n",
        )?;
        std::fs::write(
            root.join("top.bru"),
            "meta {\n  name: Top\n  seq: 1\n}\n\nget {\n  url: http://x\n}\n",
        )?;
        std::fs::write(
            root.join("live.bru"),
            "meta {\n  name: Live\n  type: grpc\n  seq: 2\n}\n",
        )?;
        let tree = Tree::scan(root)?;
        let items = catalog(&tree, root);
        let listed: Vec<_> = items
            .iter()
            .map(|i| (i.display_name(), i.badge(), i.tags.join(",")))
            .collect();
        assert_eq!(
            listed,
            [
                (
                    "users/admin/Get admin".into(),
                    "GET".into(),
                    "smoke,team,secure".into()
                ),
                ("users/List".into(), "POST".into(), "team".into()),
                ("Top".into(), "GET".into(), String::new()),
                ("Live".into(), "GRPC".into(), String::new()),
            ]
        );
        assert!(!items[3].runnable());
        Ok(())
    }

    #[test]
    fn badges_shorten_long_methods() {
        let mut i = item("a.bru", Kind::Http, &[]);
        i.method = "OPTIONS".into();
        assert_eq!(i.badge(), "OPT");
        i.method = "PATCH".into();
        assert_eq!(i.badge(), "PATCH");
        assert_eq!(item("a.bru", Kind::WebSocket, &[]).badge(), "WS");
        assert_eq!(item("a.bru", Kind::Graphql, &[]).badge(), "GQL");
    }

    #[test]
    fn configuration_selects_reorders_and_resets() {
        let items = vec![
            item("a.bru", Kind::Http, &["smoke"]),
            item("b.bru", Kind::Http, &[]),
            item("ws.bru", Kind::WebSocket, &[]),
            item("c.bru", Kind::Graphql, &["smoke"]),
        ];
        let none = Tags::default();
        let mut config = Config::default();
        config.sync(&items, &none);
        let names = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&config.selected), ["a", "b", "c"]);
        assert_eq!(config.enabled_count(&items, &none), 3);
        assert!(config.all_selected(&items, &none));
        config.select_all(&items, &none);
        assert!(config.selected.is_empty());
        config.select_all(&items, &none);
        assert_eq!(names(&config.selected), ["a", "b", "c"]);
        // WebSocket requests never select.
        config.toggle(&items[2], &none);
        assert_eq!(config.selected.len(), 3);
        config.toggle(&items[0], &none);
        assert_eq!(names(&config.selected), ["b", "c"]);
        // Drop c above b, then a below c; the selection follows the order.
        config.drop_at(&items[3].path, 1, false);
        assert_eq!(names(&config.order), ["a", "c", "b", "ws"]);
        config.drop_at(&items[0].path, 1, true);
        assert_eq!(names(&config.order), ["c", "a", "b", "ws"]);
        config.toggle(&items[0], &none);
        assert_eq!(names(&config.selected), ["c", "a", "b"]);
        assert_eq!(
            names(
                &config
                    .ordered(&items)
                    .iter()
                    .map(|i| i.path.clone())
                    .collect::<Vec<_>>()
            ),
            ["c", "a", "b", "ws"]
        );
        // A new catalog keeps the order and appends new requests unselected.
        let mut more = items.clone();
        more.insert(0, item("new.bru", Kind::Http, &[]));
        more.retain(|i| i.name != "b");
        config.sync(&more, &none);
        assert_eq!(names(&config.order), ["c", "a", "ws", "new"]);
        assert_eq!(names(&config.selected), ["c", "a"]);
        config.reset(&more, &none);
        assert_eq!(names(&config.order), ["new", "a", "ws", "c"]);
        assert_eq!(names(&config.selected), ["new", "a", "c"]);
    }

    #[test]
    fn tag_changes_deselect_and_restore_requests() {
        let items = vec![
            item("a.bru", Kind::Http, &["smoke"]),
            item("b.bru", Kind::Http, &[]),
        ];
        let mut config = Config::default();
        config.sync(&items, &Tags::default());
        let smoke = tags(&["smoke"], &[]);
        config.tags_changed(&items, &smoke);
        assert_eq!(config.selected, [items[0].path.clone()]);
        assert_eq!(config.enabled_count(&items, &smoke), 1);
        assert!(disabled(&items[1], &smoke));
        config.toggle(&items[1], &smoke);
        assert_eq!(config.selected.len(), 1);
        config.tags_changed(&items, &Tags::default());
        assert_eq!(
            config.selected,
            [items[0].path.clone(), items[1].path.clone()]
        );
        // Deselect All forgets what a filter deselected.
        config.tags_changed(&items, &smoke);
        config.select_all(&items, &smoke);
        config.tags_changed(&items, &Tags::default());
        assert!(config.selected.is_empty());
    }

    #[test]
    fn queue_follows_scope_tags_and_selected_order() {
        let items = vec![
            item("f/sub/deep.bru", Kind::Http, &["smoke"]),
            item("f/one.bru", Kind::Http, &["smoke", "wip"]),
            item("f/grpc.bru", Kind::Grpc, &[]),
            item("top.bru", Kind::Http, &[]),
        ];
        let none = Tags::default();
        let folder = Some(PathBuf::from("/c/f"));
        let all = Scope {
            folder: None,
            recursive: true,
        };
        let recursive = Scope {
            folder: folder.clone(),
            recursive: true,
        };
        let flat = Scope {
            folder,
            recursive: false,
        };
        assert_eq!(
            names(&queue(&items, &all, &none, None)),
            ["deep", "one", "grpc", "top"]
        );
        assert_eq!(
            names(&queue(&items, &recursive, &none, None)),
            ["deep", "one", "grpc"]
        );
        assert_eq!(names(&queue(&items, &flat, &none, None)), ["one", "grpc"]);
        let root_only = Scope {
            folder: None,
            recursive: false,
        };
        assert_eq!(names(&queue(&items, &root_only, &none, None)), ["top"]);
        assert_eq!(
            names(&queue(&items, &all, &tags(&["smoke"], &[]), None)),
            ["deep", "one"]
        );
        assert_eq!(
            names(&queue(&items, &all, &tags(&["smoke"], &["wip"]), None)),
            ["deep"]
        );
        assert_eq!(
            names(&queue(&items, &all, &tags(&[], &["wip"]), None)),
            ["deep", "grpc", "top"]
        );
        let selected = [items[3].path.clone(), items[0].path.clone()];
        assert_eq!(
            names(&queue(&items, &all, &none, Some(&selected))),
            ["top", "deep"]
        );
        // An empty selection runs everything, as Bruno does.
        assert_eq!(queue(&items, &all, &none, Some(&[])).len(), 4);
        assert_eq!(runnable_count(&items, &recursive, &none), 2);
        assert_eq!(runnable_count(&items, &flat, &tags(&[], &["wip"])), 0);
    }

    #[test]
    fn result_filters_count_like_bruno() {
        let v = |status: Status, tests_failed| Verdict {
            status,
            tests_failed,
        };
        let verdicts = [
            v(Status::Completed, false),
            v(Status::Completed, true),
            v(Status::Error("boom".into()), false),
            v(Status::Skipped("gRPC request skipped".into()), false),
            v(Status::Running, false),
        ];
        let counts: Vec<usize> = Filter::ALL.iter().map(|f| f.count(&verdicts)).collect();
        assert_eq!(counts, [5, 1, 2, 1]);
        assert!(verdicts[4].pending() && !verdicts[4].passed() && !verdicts[4].failed());
        assert!(Filter::Passed.shows_test(true) && !Filter::Passed.shows_test(false));
        assert!(Filter::Failed.shows_test(false) && !Filter::Failed.shows_test(true));
        assert!(Filter::All.shows_test(false) && Filter::Skipped.shows_test(true));
    }

    #[test]
    fn delay_reads_like_number() {
        assert_eq!(delay_ms(""), 0);
        assert_eq!(delay_ms(" 250 "), 250);
        assert_eq!(delay_ms("12.7"), 12);
        assert_eq!(delay_ms("-5"), 0);
        assert_eq!(delay_ms("abc"), 0);
    }
}
