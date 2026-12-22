//! Bruno's in-place Bulk Edit text (`bulkKeyValueUtils`): one `name:value`
//! per line, `//` before a disabled row.
use bruno_files::Field;

/// The Bulk Edit text while in bulk mode, with the rows it was entered
/// from: descriptions and data types are matched against those rows, so
/// typing never moves metadata between rows (`preserveMetadata`).
pub struct Bulk {
    pub text: String,
    original: Vec<Field>,
    /// The rows as the text last left them.
    synced: Vec<Field>,
}

impl Bulk {
    pub fn enter(rows: &[Field]) -> Self {
        Self {
            text: serialize(rows),
            original: rows.to_vec(),
            synced: rows.to_vec(),
        }
    }

    /// The rows the current text stands for.
    pub fn rows(&self) -> Vec<Field> {
        parse(&self.text, &self.original)
    }

    /// Start over from `rows` when they changed other than through the
    /// text (a URL edit, a reload), so the text shows them.
    pub fn follow(&mut self, rows: &[Field]) {
        if self.synced != rows {
            *self = Self::enter(rows);
        }
    }

    /// The text was edited: the rows it now stands for, if they differ
    /// from `rows`.
    pub fn edited(&mut self, rows: &[Field]) -> Option<Vec<Field>> {
        let parsed = self.rows();
        self.synced.clone_from(&parsed);
        (parsed != rows).then_some(parsed)
    }
}

pub fn serialize(rows: &[Field]) -> String {
    rows.iter()
        .map(|row| {
            format!(
                "{}{}:{}",
                if row.enabled { "" } else { "//" },
                row.name,
                row.value
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parse the text back into rows. Lines without a colon are dropped.
/// Descriptions and data types carry over by name, from the nearest
/// original row with that name (`preserveMetadata`).
pub fn parse(text: &str, original: &[Field]) -> Vec<Field> {
    let parsed: Vec<(String, String, bool)> = text
        .lines()
        .filter_map(|line| {
            let enabled = !line.trim_start().starts_with("//");
            // Like `/^\/\/\s*/`: only a `//` at the very start is removed.
            let clean = line.strip_prefix("//").map_or(line, str::trim_start);
            let (name, value) = clean.split_once(':')?;
            Some((name.trim().to_owned(), value.trim().to_owned(), enabled))
        })
        .collect();
    let mut matched = vec![false; original.len()];
    parsed
        .into_iter()
        .enumerate()
        .map(|(index, (name, value, enabled))| {
            let best = original
                .iter()
                .enumerate()
                .filter(|(i, row)| !matched[*i] && row.name == name)
                .min_by_key(|(i, _)| i.abs_diff(index))
                .map(|(i, _)| i);
            let mut field = Field {
                name,
                value,
                enabled,
                ..Default::default()
            };
            if let Some(i) = best {
                matched[i] = true;
                field.description.clone_from(&original[i].description);
                field.data_type.clone_from(&original[i].data_type);
            }
            field
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, value: &str, enabled: bool, description: &str) -> Field {
        Field {
            name: name.into(),
            value: value.into(),
            enabled,
            description: description.into(),
            ..Default::default()
        }
    }

    #[test]
    fn round_trip_with_disabled_rows_and_descriptions() {
        let rows = vec![
            row("Accept", "application/json", true, "format"),
            row("X-Debug", "1", false, "debug"),
        ];
        let text = serialize(&rows);
        assert_eq!(text, "Accept:application/json\n//X-Debug:1");
        assert_eq!(parse(&text, &rows), rows);
    }

    #[test]
    fn parse_trims_skips_lines_without_colon_and_keeps_colons_in_values() {
        let parsed = parse(" a : b:c \nnot a pair\n// off: x\n\n", &[]);
        assert_eq!(
            parsed,
            vec![row("a", "b:c", true, ""), row("off", "x", false, "")]
        );
    }

    #[test]
    fn duplicates_take_the_nearest_original_description() {
        let original = vec![row("A", "1", true, "first"), row("A", "2", true, "second")];
        let parsed = parse("B:0\nA:2\nA:1", &original);
        assert_eq!(parsed[0].description, "");
        assert_eq!(parsed[1].description, "second");
        assert_eq!(parsed[2].description, "first");
    }
}

#[cfg(test)]
#[path = "bulk_qa_tests.rs"]
mod qa_tests;

#[cfg(test)]
mod bulk_state_tests {
    use super::*;

    /// Metadata is matched against the rows bulk mode was entered with, so
    /// deleting and retyping a line gets its description back.
    #[test]
    fn rows_match_the_rows_bulk_mode_started_from() {
        let row = |name: &str, description: &str| Field {
            name: name.into(),
            value: "1".into(),
            enabled: true,
            description: description.into(),
            ..Default::default()
        };
        let mut state = Bulk::enter(&[row("A", "a"), row("B", "b")]);
        state.text = "B:1".into();
        assert_eq!(state.rows(), vec![row("B", "b")]);
        state.text = "A:1\nB:1".into();
        assert_eq!(state.rows(), vec![row("A", "a"), row("B", "b")]);
    }

    /// Rows changed outside the text (a URL edit, a reload) show in it;
    /// rows the text itself made do not reset it.
    #[test]
    fn the_text_follows_rows_changed_elsewhere() {
        let row = |name: &str| Field {
            name: name.into(),
            value: "1".into(),
            enabled: true,
            ..Default::default()
        };
        let mut rows = vec![row("a")];
        let mut state = Bulk::enter(&rows);
        state.text = "a:1\nb".into();
        // `b` has no colon yet: the rows stay, the text is kept.
        assert_eq!(state.edited(&rows), None);
        state.follow(&rows);
        assert_eq!(state.text, "a:1\nb");
        state.text = "a:1\nb:1".into();
        rows = state.edited(&rows).unwrap();
        state.follow(&rows);
        assert_eq!(state.text, "a:1\nb:1");
        // The URL drops `a`.
        rows.remove(0);
        state.follow(&rows);
        assert_eq!(state.text, "b:1");
    }
}
