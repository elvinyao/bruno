//! Window-free rules of Bruno's environment screens: name validation, the
//! list search and multi-selection, the variables table's search, sort and
//! name checks, the color picker's palette, and the inheritance warning.
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashSet},
};

/// Bruno's preset swatches, in its order.
pub const PRESET_COLORS: [&str; 6] = [
    "#CE4F3B", "#2E8A54", "#346AB2", "#C77A0F", "#B83D7F", "#8D44B2",
];

/// The stops of the custom color slider.
pub const COLOR_RANGE: [&str; 6] = [
    "#D85D43", "#F4BB74", "#61DCB1", "#7EBDF2", "#D48ADE", "#B491E5",
];

pub use crate::theme::parse_hex;

/// Lower-case hex, shortened to `#rgb` when every pair repeats a digit, as
/// the `polished` library Bruno uses writes it.
pub fn to_hex([r, g, b]: [u8; 3]) -> String {
    let full = format!("#{r:02x}{g:02x}{b:02x}");
    let bytes = full.as_bytes();
    if bytes[1] == bytes[2] && bytes[3] == bytes[4] && bytes[5] == bytes[6] {
        format!("#{}{}{}", &full[1..2], &full[3..4], &full[5..6])
    } else {
        full
    }
}

/// The slider color at `position` (0 to 100), interpolated between stops.
pub fn interpolate(position: u8) -> String {
    let count = COLOR_RANGE.len();
    let scaled = f64::from(position.min(100)) / 100. * (count - 1) as f64;
    let index = scaled.floor() as usize;
    if index >= count - 1 {
        return COLOR_RANGE[count - 1].to_owned();
    }
    let fraction = scaled - index as f64;
    let from = parse_hex(COLOR_RANGE[index]).unwrap_or_default();
    let to = parse_hex(COLOR_RANGE[index + 1]).unwrap_or_default();
    let mix = |i: usize| {
        let value = f64::from(from[i]) + (f64::from(to[i]) - f64::from(from[i])) * fraction;
        // JavaScript's Math.round rounds halves up.
        (value + 0.5).floor() as u8
    };
    to_hex([mix(0), mix(1), mix(2)])
}

/// The slider position whose color is nearest to `color`.
pub fn closest_position(color: &str) -> u8 {
    let target = parse_hex(color).unwrap_or_default();
    let mut best = (0, f64::INFINITY);
    for position in 0..=100 {
        let c = parse_hex(&interpolate(position)).unwrap_or_default();
        let distance = (0..3)
            .map(|i| (f64::from(target[i]) - f64::from(c[i])).powi(2))
            .sum::<f64>()
            .sqrt();
        if distance < best.1 {
            best = (position, distance);
        }
    }
    best.0
}

/// The picker's custom swatch and slider position for a saved color.
pub fn custom_color(color: Option<&str>) -> (String, u8) {
    match color {
        Some(c) if !PRESET_COLORS.contains(&c) && parse_hex(c).is_some() => {
            (c.to_owned(), closest_position(c))
        }
        _ => (COLOR_RANGE[0].to_owned(), 0),
    }
}

/// The environment name of a file: its name without the extension.
pub fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

fn normalized(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The list's and the Create modal's checks: required, Bruno's file name
/// rules and a case-insensitive duplicate among `files` (except `current`).
pub fn name_error(name: &str, files: &[String], current: Option<&str>) -> Option<String> {
    if name.trim().is_empty() {
        return Some("Name is required".into());
    }
    if let Some(error) = crate::fsops::name_error(name) {
        return Some(error);
    }
    let wanted = normalized(name);
    files
        .iter()
        .filter(|file| Some(file.as_str()) != current)
        .any(|file| normalized(stem(file)) == wanted)
        .then(|| "Environment already exists".into())
}

/// The Rename action of the details header checks the length first.
pub fn rename_error(name: &str, files: &[String], current: Option<&str>) -> Option<String> {
    if !name.trim().is_empty() && crate::fsops::js_len(name) > 255 {
        return Some("Must be 255 characters or less".into());
    }
    name_error(name, files, current)
}

/// The Copy Environment modal's checks.
pub fn copy_name_error(name: &str) -> Option<String> {
    if name.is_empty() {
        Some("name is required".into())
    } else if crate::fsops::js_len(name) > 50 {
        Some("must be 50 characters or less".into())
    } else {
        None
    }
}

/// Files whose name contains the trimmed query, ignoring case.
pub fn filter<'a>(files: &'a [String], query: &str) -> Vec<&'a String> {
    let query = query.trim().to_lowercase();
    files
        .iter()
        .filter(|file| stem(file).to_lowercase().contains(&query))
        .collect()
}

/// The selector's width: eight pixels a UTF-16 unit (JavaScript's
/// `name.length`), within Bruno's bounds.
pub fn dropdown_width(files: &[String]) -> f32 {
    let longest = files
        .iter()
        .map(|file| crate::fsops::js_len(stem(file)))
        .max()
        .unwrap_or(0);
    (longest as f32 * 8.).clamp(192., 650.)
}

/// The environments list's multi-selection.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Selection {
    selected: Vec<String>,
    last: Option<String>,
}

/// How a row was clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Click {
    Plain,
    /// Cmd on macOS, Ctrl elsewhere.
    Toggle,
    Range,
}

impl Selection {
    /// Selected files that the search shows, in selection order.
    pub fn visible(&self, shown: &[&String]) -> Vec<String> {
        self.selected
            .iter()
            .filter(|file| shown.contains(file))
            .cloned()
            .collect()
    }

    pub fn is_selected(&self, file: &str, shown: &[&String]) -> bool {
        shown.iter().any(|f| *f == file) && self.selected.iter().any(|f| f == file)
    }

    pub fn is_all_selected(&self, shown: &[&String]) -> bool {
        !shown.is_empty() && shown.iter().all(|f| self.selected.contains(f))
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.last = None;
    }

    /// Select or unselect every shown file.
    pub fn select_all(&mut self, shown: &[&String]) {
        if self.is_all_selected(shown) {
            self.selected.retain(|file| !shown.contains(&file));
            self.last = None;
            return;
        }
        for file in shown {
            if !self.selected.contains(file) {
                self.selected.push((*file).clone());
            }
        }
        self.last = shown.last().map(|f| (*f).clone());
    }

    /// Returns true when a plain click should open the environment.
    pub fn click(&mut self, file: &str, how: Click, shown: &[&String], open: Option<&str>) -> bool {
        match how {
            Click::Toggle => {
                if let Some(i) = self.selected.iter().position(|f| f == file) {
                    self.selected.remove(i);
                } else {
                    self.selected.push(file.to_owned());
                }
                self.last = Some(file.to_owned());
                false
            }
            Click::Range => {
                let anchor = self.last.as_deref().or(open);
                let index =
                    |name: Option<&str>| shown.iter().position(|f| Some(f.as_str()) == name);
                match (index(anchor), index(Some(file))) {
                    (Some(a), Some(b)) => {
                        for f in &shown[a.min(b)..=a.max(b)] {
                            if !self.selected.contains(f) {
                                self.selected.push((*f).clone());
                            }
                        }
                    }
                    _ => {
                        if !self.selected.iter().any(|f| f == file) {
                            self.selected.push(file.to_owned());
                        }
                    }
                }
                self.last = Some(file.to_owned());
                false
            }
            Click::Plain => {
                // Like Bruno, the range anchor stays when nothing was selected.
                if !self.selected.is_empty() {
                    self.clear();
                }
                true
            }
        }
    }

    /// Follow a rename of a selected file.
    pub fn rename(&mut self, from: &str, to: &str) {
        for file in self.selected.iter_mut().chain(self.last.as_mut()) {
            if file == from {
                *file = to.to_owned();
            }
        }
    }
}

/// The menu and Delete shortcut act on the selection when the row is part
/// of a multiple selection, on the row otherwise.
pub fn targets(selection: &[String], row: &str) -> Vec<String> {
    if selection.len() > 1 && selection.iter().any(|f| f == row) {
        selection.to_vec()
    } else {
        vec![row.to_owned()]
    }
}

/// Order of deletion so that children go before the environments they
/// extend. `parents` maps a name to its parent's name.
pub fn deletion_order(files: &[String], parents: &BTreeMap<String, Option<String>>) -> Vec<String> {
    let depth = |file: &String| {
        let mut seen = HashSet::new();
        let mut name = stem(file).to_owned();
        let mut depth = 0;
        while let Some(Some(parent)) = parents.get(&name) {
            if !seen.insert(parent.clone()) || !files.iter().any(|f| stem(f) == parent) {
                break;
            }
            depth += 1;
            name = parent.clone();
        }
        depth
    };
    let mut ordered = files.to_vec();
    ordered.sort_by_key(|file| std::cmp::Reverse(depth(file)));
    ordered
}

/// The Name header's sort, cycled by clicks.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Sort {
    #[default]
    Default,
    Asc,
    Desc,
}

impl Sort {
    pub fn next(self) -> Self {
        match self {
            Sort::Default => Sort::Asc,
            Sort::Asc => Sort::Desc,
            Sort::Desc => Sort::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::Default => "Default order",
            Sort::Asc => "Sorted A-Z",
            Sort::Desc => "Sorted Z-A",
        }
    }

    /// Display order of `names`, as indices.
    pub fn order(self, names: &[&str]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..names.len()).collect();
        match self {
            Sort::Default => {}
            Sort::Asc => order.sort_by(|&a, &b| natural(names[a], names[b])),
            Sort::Desc => order.sort_by(|&a, &b| natural(names[b], names[a])),
        }
        order
    }
}

/// The base letter of a Latin letter with an accent, lower-cased, as
/// `localeCompare`'s base sensitivity sees it. Other characters are only
/// lower-cased.
fn base_letter(c: char) -> char {
    // U+00C0 to U+00FF; `*` keeps the character.
    const LATIN1: &str = "aaaaaaaceeeeiiiidnooooo*ouuuuy**aaaaaaaceeeeiiiidnooooo*ouuuuy*y";
    // U+0100 to U+017F.
    const EXTENDED_A: &str = "aaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiiiiijjkkkllllllllllnnnnnnnnnoooooooorrrrrrssssssssttttttuuuuuuuuuuuuwwyyyzzzzzzs";
    let table = |table: &str, from: u32| {
        table
            .chars()
            .nth((c as u32 - from) as usize)
            .filter(|b| *b != '*')
    };
    let folded = match c as u32 {
        0xc0..=0xff => table(LATIN1, 0xc0),
        0x100..=0x17f => table(EXTENDED_A, 0x100),
        _ => None,
    };
    folded.unwrap_or_else(|| c.to_lowercase().next().unwrap_or(c))
}

/// `localeCompare` with base sensitivity: case and Latin accents are
/// ignored; with `numeric`, runs of digits compare as numbers.
fn locale_compare(a: &str, b: &str, numeric: bool) -> Ordering {
    let mut x = a.chars().peekable();
    let mut y = b.chars().peekable();
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if numeric && c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().filter(|c| c.is_ascii_digit()) {
                        digits.push(*c);
                        it.next();
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let order = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                let order = base_letter(c).cmp(&base_letter(d));
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// `localeCompare` with base sensitivity and numeric collation: case and
/// accents are ignored and runs of digits compare as numbers.
pub fn natural(a: &str, b: &str) -> Ordering {
    locale_compare(a, b, true)
}

/// The environment list's order, Bruno's `name.localeCompare`: by name,
/// ignoring case and accents. Ties fall back to the file name so the order
/// is total, which keeps a sorted list searchable.
pub fn file_order(a: &str, b: &str) -> Ordering {
    locale_compare(stem(a), stem(b), false)
        .then_with(|| locale_compare(a, b, false))
        .then_with(|| a.cmp(b))
}

/// Sort environment files in the list's order.
pub fn sort_files(files: &mut [String]) {
    files.sort_by(|a, b| file_order(a, b));
}

/// Insert `file` into a list sorted by `file_order`, once.
pub fn insert_file(files: &mut Vec<String>, file: &str) {
    if let Err(index) = files.binary_search_by(|f| file_order(f, file)) {
        files.insert(index, file.to_owned());
    }
}

pub const INVALID_VARIABLE_NAME: &str =
    "Variable contains invalid characters. Must only contain alphanumeric characters, \"-\", \"_\", \".\"";

/// Bruno's variable name check (`^[\w-.]*$`), for a row other than the
/// trailing blank one.
pub fn variable_name_error(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("Name cannot be empty")
    } else if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        Some(INVALID_VARIABLE_NAME)
    } else {
        None
    }
}

/// The variables search: name, value and description, ignoring case.
pub fn matches(query: &str, name: &str, value: &str, description: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || format!("{name}\n{value}\n{description}")
            .to_lowercase()
            .contains(&query)
}

/// Bruno's inheritance warning for `name` extending `parent`, given every
/// other environment's parent.
pub fn inheritance_warning(
    name: &str,
    parent: Option<&str>,
    parents: &BTreeMap<String, Option<String>>,
) -> Option<String> {
    let mut path = vec![name.to_owned()];
    let mut next = parent.map(str::to_owned);
    while let Some(current) = next {
        if let Some(start) = path.iter().position(|p| *p == current) {
            let mut cycle = path[start..].to_vec();
            cycle.push(current);
            return Some(format!("Circular inheritance: {}", cycle.join(" → ")));
        }
        let Some(grand) = parents.get(&current) else {
            return Some(format!(
                "Referenced parent environment not found: {current}"
            ));
        };
        path.push(current);
        next = grand.clone();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn colors_follow_polished_formatting_and_the_slider_stops() {
        assert_eq!(parse_hex("#CE4F3B"), Some([0xce, 0x4f, 0x3b]));
        assert_eq!(parse_hex("#fff"), Some([255, 255, 255]));
        assert_eq!(parse_hex("blue"), None);
        assert_eq!(to_hex([255, 255, 255]), "#fff");
        assert_eq!(to_hex([0xd8, 0x5d, 0x43]), "#d85d43");
        assert_eq!(interpolate(0), "#d85d43");
        assert_eq!(interpolate(20), "#f4bb74");
        assert_eq!(interpolate(100), "#B491E5");
        // Halfway between the first two stops, rounded like Math.round.
        assert_eq!(interpolate(10), "#e68c5c");
        assert_eq!(closest_position("#f4bb74"), 20);
        assert_eq!(closest_position("#B491E5"), 100);
        assert_eq!(custom_color(Some("#CE4F3B")), ("#D85D43".into(), 0));
        assert_eq!(custom_color(Some("#7ebdf2")), ("#7ebdf2".into(), 60));
        assert_eq!(custom_color(None).1, 0);
    }

    #[test]
    fn names_are_checked_like_bruno() {
        let envs = files(&["Dev.bru", "qa.bru"]);
        assert_eq!(name_error(" ", &envs, None).unwrap(), "Name is required");
        assert_eq!(
            name_error("dev ", &envs, None).unwrap(),
            "Special characters aren't allowed in the name. Invalid character ' '."
        );
        assert_eq!(
            name_error("dev", &envs, None).unwrap(),
            "Environment already exists"
        );
        assert_eq!(name_error("DEV", &envs, Some("Dev.bru")), None);
        assert_eq!(
            name_error("a/b", &envs, None).unwrap(),
            "Special characters aren't allowed in the name. Invalid character '/'."
        );
        assert_eq!(
            name_error("CON", &envs, None).unwrap(),
            "Name cannot be a reserved device name."
        );
        assert_eq!(
            rename_error(&"x".repeat(256), &envs, None).unwrap(),
            "Must be 255 characters or less"
        );
        assert_eq!(copy_name_error("").unwrap(), "name is required");
        assert_eq!(
            copy_name_error(&"x".repeat(51)).unwrap(),
            "must be 50 characters or less"
        );
        assert_eq!(copy_name_error("Dev - Copy"), None);
    }

    #[test]
    fn search_filters_names_and_sizes_the_dropdown() {
        let envs = files(&["Local.bru", "Staging.yml", "prod.bru"]);
        assert_eq!(filter(&envs, " LO "), [&envs[0]]);
        assert_eq!(filter(&envs, "").len(), 3);
        assert!(filter(&envs, "bru").is_empty());
        assert_eq!(dropdown_width(&envs), 192.);
        assert_eq!(dropdown_width(&files(&[&"x".repeat(30)])), 240.);
        assert_eq!(dropdown_width(&files(&[&"x".repeat(100)])), 650.);
    }

    #[test]
    fn multi_selection_toggles_ranges_and_selects_all() {
        let envs = files(&["a.bru", "b.bru", "c.bru", "d.bru"]);
        let shown: Vec<&String> = envs.iter().collect();
        let mut s = Selection::default();
        assert!(!s.click("b.bru", Click::Toggle, &shown, None));
        assert!(!s.click("d.bru", Click::Range, &shown, None));
        assert_eq!(s.visible(&shown), ["b.bru", "c.bru", "d.bru"]);
        s.click("c.bru", Click::Toggle, &shown, None);
        assert_eq!(s.visible(&shown), ["b.bru", "d.bru"]);
        // A range starts from the open environment when nothing was clicked.
        let mut s = Selection::default();
        s.click("c.bru", Click::Range, &shown, Some("a.bru"));
        assert_eq!(s.visible(&shown), ["a.bru", "b.bru", "c.bru"]);
        // Rows hidden by the search do not count.
        let filtered = vec![&envs[0], &envs[1]];
        assert_eq!(s.visible(&filtered), ["a.bru", "b.bru"]);
        assert!(s.is_all_selected(&filtered));
        s.select_all(&filtered);
        assert_eq!(s.visible(&shown), ["c.bru"]);
        s.select_all(&shown);
        assert!(s.is_all_selected(&shown));
        assert!(s.click("a.bru", Click::Plain, &shown, None));
        assert!(s.visible(&shown).is_empty());
        let selected = files(&["a.bru", "b.bru"]);
        assert_eq!(targets(&selected, "b.bru"), selected);
        assert_eq!(targets(&selected, "c.bru"), ["c.bru"]);
        assert_eq!(targets(&selected[..1], "a.bru"), ["a.bru"]);
        let mut s = Selection::default();
        s.click("a.bru", Click::Toggle, &shown, None);
        s.rename("a.bru", "z.bru");
        assert!(s.is_selected("z.bru", &[&"z.bru".to_string()]));
    }

    #[test]
    fn children_are_deleted_before_their_parents() {
        let parents = BTreeMap::from([
            ("base".to_string(), None),
            ("qa".to_string(), Some("base".to_string())),
            ("dev".to_string(), Some("qa".to_string())),
        ]);
        let order = deletion_order(&files(&["base.bru", "dev.bru", "qa.bru"]), &parents);
        assert_eq!(order, ["dev.bru", "qa.bru", "base.bru"]);
    }

    #[test]
    fn sort_cycles_and_compares_like_locale_compare() {
        assert_eq!(Sort::Default.next(), Sort::Asc);
        assert_eq!(Sort::Desc.next(), Sort::Default);
        assert_eq!(Sort::Asc.label(), "Sorted A-Z");
        let names = ["b", "item10", "A", "item2"];
        assert_eq!(Sort::Asc.order(&names), [2, 0, 3, 1]);
        assert_eq!(Sort::Desc.order(&names), [1, 3, 0, 2]);
        assert_eq!(Sort::Default.order(&names), [0, 1, 2, 3]);
    }

    #[test]
    fn variable_names_and_search() {
        assert_eq!(variable_name_error(""), Some("Name cannot be empty"));
        assert_eq!(variable_name_error("a b"), Some(INVALID_VARIABLE_NAME));
        assert_eq!(variable_name_error("api.v2-key_1"), None);
        assert!(matches("HOST", "host", "x", ""));
        assert!(matches("staging", "url", "https://staging", ""));
        assert!(matches("note", "a", "b", "a note"));
        assert!(!matches("zzz", "a", "b", "c"));
        assert!(matches("  ", "a", "b", "c"));
    }

    #[test]
    fn inheritance_warnings_name_the_missing_parent_or_the_cycle() {
        let parents = BTreeMap::from([
            ("base".to_string(), Some("dev".to_string())),
            ("qa".to_string(), Some("ghost".to_string())),
        ]);
        assert_eq!(inheritance_warning("dev", None, &parents), None);
        assert_eq!(
            inheritance_warning("dev", Some("base"), &parents).unwrap(),
            "Circular inheritance: dev → base → dev"
        );
        assert_eq!(
            inheritance_warning("dev", Some("qa"), &parents).unwrap(),
            "Referenced parent environment not found: ghost"
        );
        assert_eq!(
            inheritance_warning("dev", Some("nope"), &parents).unwrap(),
            "Referenced parent environment not found: nope"
        );
    }
}

#[cfg(test)]
#[path = "envmodel_qa_tests.rs"]
mod qa_tests;
