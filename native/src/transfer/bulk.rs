//! Bulk Import (`BulkImportCollectionLocation`, import type `multiple`):
//! several collection files picked or dropped at once, each imported as
//! its own collection into one location.
//!
//! Bruno's ZIP flavour of this dialog (import type `bulk`, with the
//! Environments list and Environment Assignment) has no source in the
//! app any more: `readImportFiles` only ever makes `multiple`, so those
//! controls never show there and are not drawn here either.
use super::detect::{self, ImportOptions, Kind, Source};
use super::js::at;
use super::write::{self, FileFormat, Written};
use super::{openapi, Issue};
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const NO_VALID: &str = "No valid collections found in the selected files";

/// A row's import state (`STATUS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Loading,
    Success,
    Error,
}

/// One file of the selection.
#[derive(Clone, Debug)]
pub struct Row {
    pub source: Source,
    /// `getCollectionName`.
    pub name: String,
    /// The file's name, under the title.
    pub file_name: String,
    pub status: Option<Status>,
    pub error: String,
    /// The name after duplicate renaming, shown in the summary.
    pub renamed: Option<String>,
    /// What could not be imported as it was (`importIssues`).
    pub issues: Vec<Issue>,
    pub selected: bool,
}

/// Read several files (`readSeveralFiles`): the ones that do not parse
/// or are not a known format are skipped by name; none at all is an error.
pub fn read_several(paths: &[PathBuf]) -> Result<(Vec<Source>, Vec<String>)> {
    let mut sources = vec![];
    let mut skipped = vec![];
    for path in paths {
        match detect::read_file(path) {
            Ok(s) if s.kind != Kind::BrunoZip && s.kind != Kind::Wsdl => sources.push(s),
            _ => skipped.push(
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string()),
            ),
        }
    }
    if sources.is_empty() {
        return Err(anyhow!(NO_VALID));
    }
    Ok((sources, skipped))
}

/// The toast for skipped files (`loadImportData`).
pub fn skipped_toast(skipped: &[String]) -> Option<String> {
    match skipped.len() {
        0 => None,
        1 => Some(format!(
            "{} isn’t a valid collection, so it was skipped.",
            skipped[0]
        )),
        _ => Some(format!(
            "{} aren’t valid collections, so they were skipped.",
            skipped.join(", ")
        )),
    }
}

fn is_openapi(s: &Source) -> bool {
    s.kind == Kind::OpenApi
}

fn is_swagger2(s: &Source) -> bool {
    is_openapi(s) && openapi::is_swagger2(&s.data)
}

/// `canSyncSpec`: an OpenAPI 3 spec read from a file.
fn can_sync(s: &Source) -> bool {
    is_openapi(s) && !openapi::is_swagger2(&s.data) && s.file_path.is_some()
}

fn default_openapi() -> openapi::Options {
    openapi::Options::default()
}

/// The dialog's state.
pub struct Bulk {
    pub rows: Vec<Row>,
    pub search: String,
    pub location: String,
    pub touched: bool,
    pub show_format: bool,
    pub format: FileFormat,
    pub openapi: openapi::Options,
    pub check_spec_updates: bool,
    /// The "OpenAPI Import configuration" section is open.
    pub advanced: bool,
    /// Import was pressed: the dialog shows progress and "Close".
    pub started: bool,
    /// The import is still running.
    pub running: bool,
    /// "Error Details" for this message.
    pub error_details: Option<String>,
}

impl Bulk {
    pub fn new(sources: Vec<Source>, default_location: &str) -> Self {
        let rows = sources
            .into_iter()
            .map(|source| Row {
                name: detect::collection_name(&source),
                file_name: source
                    .file_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                source,
                status: None,
                error: String::new(),
                renamed: None,
                issues: vec![],
                selected: true,
            })
            .collect();
        Self {
            rows,
            search: String::new(),
            location: default_location.to_owned(),
            touched: false,
            show_format: false,
            format: FileFormat::default(),
            openapi: default_openapi(),
            check_spec_updates: false,
            advanced: false,
            started: false,
            running: false,
            error_details: None,
        }
    }

    /// Rows in display order: selected first, each group in file order.
    pub fn sorted(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        order.sort_by_key(|&i| !self.rows[i].selected);
        order
    }

    /// The sorted rows the search keeps (title and file name, fuzzy).
    pub fn filtered(&self) -> Vec<usize> {
        let sorted = self.sorted();
        let keys: Vec<String> = sorted
            .iter()
            .map(|&i| {
                let r = &self.rows[i];
                [r.name.as_str(), r.file_name.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        crate::grpc::pickers::fuzzy_search(self.search.trim(), &keys)
            .into_iter()
            .map(|k| sorted[k])
            .collect()
    }

    pub fn selected_count(&self) -> usize {
        self.rows.iter().filter(|r| r.selected).count()
    }

    fn selected(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.selected)
    }

    /// `changeSelectedCollections`: turning off the last syncable spec
    /// turns Check for Spec Updates off; the last OpenAPI file, the
    /// OpenAPI settings back to their defaults.
    fn selection_changed(&mut self) {
        if !self.selected().any(|r| can_sync(&r.source)) {
            self.check_spec_updates = false;
        }
        if !self.selected().any(|r| is_openapi(&r.source)) {
            self.openapi = default_openapi();
        }
    }

    pub fn toggle(&mut self, i: usize) {
        if let Some(r) = self.rows.get_mut(i) {
            r.selected = !r.selected;
        }
        self.selection_changed();
    }

    /// "Select all" over the rows the search shows.
    pub fn select_all(&mut self, on: bool) {
        for i in self.filtered() {
            self.rows[i].selected = on;
        }
        self.selection_changed();
    }

    /// The checkbox state of "Select all": (all, some but not all).
    pub fn select_all_state(&self) -> (bool, bool) {
        let shown = self.filtered();
        let picked = shown.iter().filter(|&&i| self.rows[i].selected).count();
        let all = !shown.is_empty() && picked == shown.len();
        (all, picked > 0 && !all)
    }

    /// The section shows when any file is an OpenAPI spec.
    pub fn show_openapi(&self) -> bool {
        self.rows.iter().any(|r| is_openapi(&r.source))
    }

    /// Its controls work when a selected file is one.
    pub fn openapi_enabled(&self) -> bool {
        self.selected().any(|r| is_openapi(&r.source))
    }

    pub fn can_check_updates(&self) -> bool {
        self.selected().any(|r| can_sync(&r.source))
    }

    /// `showSwagger2SyncReason`: the Swagger 2 description replaces the
    /// usual one when only Swagger 2 specs could be synced.
    pub fn swagger2_reason(&self) -> bool {
        let files: Vec<&Source> = if self.openapi_enabled() {
            self.selected().map(|r| &r.source).collect()
        } else {
            self.rows.iter().map(|r| &r.source).collect()
        };
        files.iter().any(|s| is_swagger2(s)) && !files.iter().any(|s| can_sync(s))
    }

    /// The note under the switch when it is on and a Swagger 2 spec is
    /// selected.
    pub fn swagger2_note(&self) -> bool {
        self.check_spec_updates && self.selected().any(|r| is_swagger2(&r.source))
    }

    /// `(failed/total failed)` of the summary.
    pub fn failed_count(&self) -> usize {
        self.selected()
            .filter(|r| r.status == Some(Status::Error))
            .count()
    }

    pub fn location_error(&self) -> Option<&'static str> {
        let l = self.location.trim();
        if l.is_empty() {
            Some("Location is required")
        } else if l.chars().count() > 500 {
            Some("must be 500 characters or less")
        } else {
            None
        }
    }

    /// The import of the selected rows, in file order.
    pub fn plan(&self) -> Vec<Job> {
        (0..self.rows.len())
            .filter(|&i| self.rows[i].selected)
            .map(|i| {
                let source = self.rows[i].source.clone();
                let options = ImportOptions {
                    format: self.format,
                    openapi: self.openapi.clone(),
                    preserve_scripts: false,
                    check_spec_updates: self.check_spec_updates && can_sync(&source),
                };
                Job {
                    row: i,
                    source,
                    options,
                }
            })
            .collect()
    }

    /// Mark every planned row as loading (`initialStatus`).
    pub fn start(&mut self, jobs: &[Job]) {
        self.started = true;
        self.running = true;
        for job in jobs {
            let row = &mut self.rows[job.row];
            row.status = Some(Status::Loading);
            row.error.clear();
            row.renamed = None;
            row.issues.clear();
        }
    }

    /// One row finished; `renamed` is its name after duplicate renaming.
    pub fn finish(&mut self, row: usize, result: &Result<Written>, renamed: Option<String>) {
        let Some(r) = self.rows.get_mut(row) else {
            return;
        };
        r.renamed = renamed;
        match result {
            Ok(written) => {
                r.status = Some(Status::Success);
                r.issues = written.issues.clone();
            }
            Err(e) => {
                r.status = Some(Status::Error);
                r.error = format!("Error {e:#}");
            }
        }
    }
}

/// One collection to import.
#[derive(Clone, Debug)]
pub struct Job {
    pub row: usize,
    pub source: Source,
    pub options: ImportOptions,
}

/// Normalised for comparing names (`normalizeName`).
pub fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The issues' Copy text: `[SEVERITY] path — message` per line.
pub fn issues_text(issues: &[Issue]) -> String {
    issues
        .iter()
        .map(|i| format!("[{}] {} — {}", i.severity.to_uppercase(), i.path, i.message))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `{n} item(s) skipped`: the issues that are errors.
pub fn skipped_label(issues: &[Issue]) -> String {
    let n = issues.iter().filter(|i| i.severity == "error").count();
    format!("{n} item(s) skipped")
}

/// What Bulk Import reports of its rows' issues (`showImportIssuesToast`
/// once for all collections, and console lines per collection).
#[derive(Debug, PartialEq)]
pub struct IssuesReport {
    /// The one issues toast: `Imported with issues: {summary}` and its hint.
    pub toast: String,
    /// Console lines: `Import: {name} — skipped N item(s), M warning(s)`,
    /// then `[path] message` per issue (errors as errors, else warnings).
    pub logs: Vec<(crate::devtools::Level, String)>,
}

/// `skipped N item(s), M warning(s)` (or `N item(s) skipped, …` when
/// `toast`): the parts that are not zero.
fn issue_counts(issues: &[Issue], toast: bool) -> String {
    let errors = issues.iter().filter(|i| i.severity == "error").count();
    let warnings = issues.iter().filter(|i| i.severity == "warning").count();
    let mut parts = vec![];
    if errors > 0 {
        parts.push(if toast {
            format!("{errors} item(s) skipped")
        } else {
            format!("skipped {errors} item(s)")
        });
    }
    if warnings > 0 {
        parts.push(format!("{warnings} warning(s)"));
    }
    parts.join(", ")
}

/// The issues of the selected rows, or `None` when there are none.
pub fn issues_report(rows: &[Row]) -> Option<IssuesReport> {
    use crate::devtools::Level;
    let mut all = vec![];
    let mut logs = vec![];
    for row in rows.iter().filter(|r| r.selected && !r.issues.is_empty()) {
        logs.push((
            Level::Warn,
            format!(
                "Import: {} — {}",
                row.name,
                issue_counts(&row.issues, false)
            ),
        ));
        for issue in &row.issues {
            let level = if issue.severity == "error" {
                Level::Error
            } else {
                Level::Warn
            };
            logs.push((level, format!("[{}] {}", issue.path, issue.message)));
            all.push(issue.clone());
        }
    }
    (!all.is_empty()).then(|| IssuesReport {
        toast: format!(
            "Imported with issues: {}\nOpen DevTools console to see which items failed and why.",
            issue_counts(&all, true)
        ),
        logs,
    })
}

/// The toast when every collection is done.
pub fn done_message(succeeded: usize, failed: usize) -> String {
    format!("Import completed. {succeeded} collections imported successfully, {failed} failed.")
}

/// A converted collection, ready to write.
enum Converted {
    /// An OpenCollection bundle, written as it is.
    Bundle(Value),
    Collection(Value, Vec<Issue>),
}

impl Converted {
    fn name(&self) -> String {
        let v = match self {
            Converted::Bundle(b) => at(at(b, "info"), "name"),
            Converted::Collection(c, _) => at(c, "name"),
        };
        v.as_str().unwrap_or_default().to_owned()
    }
}

fn convert(job: &Job) -> Result<Converted> {
    match job.source.kind {
        Kind::OpenCollection => Ok(Converted::Bundle(job.source.data.clone())),
        _ => {
            let (c, issues) = detect::convert(&job.source, &job.options)?;
            Ok(Converted::Collection(c, issues))
        }
    }
}

fn write_named(converted: Converted, name: &str, job: &Job, location: &Path) -> Result<Written> {
    match converted {
        Converted::Bundle(mut data) => {
            if !data["info"].is_object() {
                data["info"] = serde_json::json!({});
            }
            data["info"]["name"] = name.into();
            write::write_opencollection(&data, location, job.options.format)
        }
        Converted::Collection(mut collection, mut issues) => {
            collection["name"] = name.into();
            if let Some(config) = collection
                .get_mut("brunoConfig")
                .and_then(Value::as_object_mut)
            {
                config.insert("name".into(), name.into());
            }
            let mut written = write::write_collection(&collection, location, job.options.format)?;
            issues.append(&mut written.issues);
            written.issues = issues;
            // Bulk Import has no Install packages step.
            written.packages = None;
            Ok(written)
        }
    }
}

/// Run the planned imports one after another, as Bruno's
/// `renderer:import-collection` does: each converted collection whose name
/// is open already or taken earlier in the batch is renamed
/// (`unique_names`), a failure moves on to the next one, and `report`
/// gets each row's outcome and its new name, if renamed.
pub fn run(
    jobs: &[Job],
    open_names: &[String],
    location: &Path,
    mut report: impl FnMut(usize, Result<Written>, Option<String>),
) {
    let existing: std::collections::HashSet<String> =
        open_names.iter().map(|n| normalize_name(n)).collect();
    let mut used = std::collections::HashSet::new();
    for job in jobs {
        let converted = match convert(job) {
            Ok(c) => c,
            Err(e) => {
                report(job.row, Err(e), None);
                continue;
            }
        };
        let original = converted.name();
        let name = next_free(&original, &existing, &used);
        used.insert(normalize_name(&name));
        let renamed = (name != original).then(|| name.clone());
        report(
            job.row,
            write_named(converted, &name, job, location),
            renamed,
        );
    }
}

/// Bruno's duplicate renaming of a bulk import: a name already open or
/// taken earlier in the batch becomes `{name} 1`, `{name} 2`...
fn next_free(
    original: &str,
    existing: &std::collections::HashSet<String>,
    used: &std::collections::HashSet<String>,
) -> String {
    let mut name = original.to_owned();
    let mut index = 0;
    while existing.contains(&normalize_name(&name)) || used.contains(&normalize_name(&name)) {
        index += 1;
        name = format!("{original} {index}");
    }
    name
}
