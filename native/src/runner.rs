//! Bruno's collection runner: the Runner tab with its run configuration,
//! tag filters and results, and the folder "Collection Runner" dialog.

#[cfg(test)]
#[path = "runner/b21_tests.rs"]
mod b21_tests;
#[cfg(test)]
#[path = "runner/b21p2_qa_tests.rs"]
mod b21p2_qa_tests;
#[cfg(test)]
#[path = "runner/b6a_qa_tests.rs"]
mod b6a_qa_tests;
#[cfg(test)]
#[path = "runner/b6b_qa_tests.rs"]
mod b6b_qa_tests;
mod modal;
mod page;
pub mod plan;
pub(crate) mod tagpicker;
#[cfg(test)]
mod tests;

use crate::{
    engine::{Engine, RunVars},
    query,
    response::{Reply, ScriptKind, TestRow, Viewer},
    workspace::{Selection, Tree},
};
use anyhow::Result;
use bruno_files::Document;
use eframe::egui::Context;
use plan::{Config, Filter, Item, Kind, Scope, Status, Tags, Verdict};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use tokio::{runtime::Runtime, task::JoinHandle};

pub use modal::Outcome as ModalOutcome;

/// One request of a run, as its result row shows it.
pub struct Entry {
    pub item: Item,
    pub verdict: Verdict,
    pub reply: Option<Box<Reply>>,
    /// The send's timeline, script errors and unresolved variables.
    pub trace: Option<Box<crate::response::Outcome>>,
    /// A request skipped by its pre-request script keeps that script's
    /// test rows, as Bruno lists them under the skipped item.
    pub skipped_tests: Vec<TestRow>,
}

/// What a run reports to the UI, by position in its queue.
enum Msg {
    Queued(usize),
    Running(usize),
    /// Not sent, with Bruno's status text and any pre-request test rows.
    Skipped(usize, String, Vec<TestRow>),
    /// A script called `bru.runner.stopExecution()`: the run ended after
    /// this request.
    Stopped,
    /// What the send left for the result's timeline and alerts; comes
    /// before its `Done`.
    Traced(usize, Box<crate::response::Outcome>),
    Done(usize, Box<Result<Reply>>),
}

/// How a run was started, to run it again.
#[derive(Clone, Debug)]
struct Plan {
    scope: Scope,
    delay: u64,
    /// Runs from the Runner tab send the configured selection.
    configured: bool,
}

struct Run {
    task: Option<JoinHandle<()>>,
    rx: mpsc::Receiver<Msg>,
    queue: Vec<Item>,
    entries: Vec<Entry>,
    ended: bool,
    plan: Plan,
    /// The run's variables, handed back to the session once it ends.
    vars: Option<RunVars>,
    /// Bruno's `runnerInfo.statusText`, shown in red over the results.
    status_text: Option<String>,
}

impl Run {
    /// The run is over: stop its task and give the session the variables
    /// it set. Later messages from the task change nothing.
    fn end(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.ended = true;
        if let Some(vars) = self.vars.take() {
            vars.write_back();
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.end();
    }
}

/// Request errors read like Bruno's, which come from its HTTP client.
const CANCELLED_REQUEST: &str = "canceled";
const CANCELLED_RUN: &str = "Runner execution cancelled";
/// Bruno's texts for `bru.runner.skipRequest()` and `stopExecution()`.
pub(crate) const SKIPPED_BY_SCRIPT: &str = "request skipped via pre-request script";
pub(crate) const RUN_TERMINATED: &str = "collection run was terminated!";

/// The runner of one collection. Bruno keeps the tags, the configuration
/// and the last run per collection for the session; so does this.
pub struct Runner {
    root: PathBuf,
    items: Vec<Item>,
    /// Every tag used in the collection, for the tag pickers.
    available: Vec<String>,
    pub config: Config,
    pub tags: Tags,
    run: Option<Run>,
    filter: Filter,
    /// The result whose response is open, by its position in the run.
    detail: Option<usize>,
    viewer: Viewer,
    pickers: [tagpicker::Picker; 2],
    /// The request being dragged in the run configuration.
    dragging: Option<PathBuf>,
    /// Counts catalogs taken, so the page knows when to order rows again.
    catalog: u64,
    /// The configuration's rows as positions in `items`, with the catalog
    /// and order revision they were worked out for.
    ordered: Option<((u64, u64), Vec<usize>)>,
    modal: Option<modal::FolderRun>,
}

async fn execute(
    engine: &Engine,
    root: &Path,
    path: PathBuf,
    selection: &Selection,
) -> Result<Reply> {
    let source = path.clone();
    let mut request =
        tokio::task::spawn_blocking(move || Document::open(&source).map(|doc| doc.request))
            .await??;
    query::on_open(&mut request);
    engine
        .send(
            request,
            Some(root.to_owned()),
            Some(path),
            selection.clone(),
        )
        .await
}

/// Whether a test, assertion or script after the response failed.
fn tests_failed(reply: &Reply) -> bool {
    let r = &reply.results;
    reply.failed
        || [&r.pre, &r.post, &r.tests, &r.assertions]
            .into_iter()
            .flatten()
            .any(|row| !row.passed)
}

/// Bruno's `appendScriptErrorResult`: a script that threw after the
/// response adds a failed row to its results.
fn add_script_errors(reply: &mut Reply) {
    for (kind, message) in &reply.script_errors {
        let (group, name) = match kind {
            ScriptKind::PostResponse => (&mut reply.results.post, "Post-Response Script Error"),
            ScriptKind::Tests => (&mut reply.results.tests, "Test Script Error"),
        };
        group.push(TestRow {
            name: name.into(),
            passed: false,
            error: Some(message.clone()),
        });
    }
}

impl Runner {
    pub fn new(root: &Path, tree: &Tree) -> Self {
        let mut runner = Self {
            root: root.to_owned(),
            items: Vec::new(),
            available: Vec::new(),
            config: Config::default(),
            tags: Tags::default(),
            run: None,
            filter: Filter::All,
            detail: None,
            viewer: Viewer::for_runner(),
            pickers: Default::default(),
            dragging: None,
            catalog: 0,
            ordered: None,
            modal: None,
        };
        runner.refresh(tree);
        runner
    }

    /// Take the collection's requests and tags after a scan.
    pub fn refresh(&mut self, tree: &Tree) {
        self.items = plan::catalog(tree, &self.root);
        self.catalog += 1;
        self.available = tree.all_tags().to_vec();
        self.config.sync(&self.items, &self.tags);
    }

    pub fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|run| !run.ended)
    }

    /// Open the folder dialog: "Run", "Recursive Run" and their settings.
    pub fn open_folder_dialog(&mut self, folder: &Path) {
        self.modal = Some(modal::FolderRun::new(folder));
    }

    pub fn dialog_open(&self) -> bool {
        self.modal.is_some()
    }

    /// The tags changed: the configuration follows them.
    fn tags_changed(&mut self) {
        self.config.tags_changed(&self.items, &self.tags);
    }

    /// Start a run, replacing the last results.
    fn start(
        &mut self,
        ctx: &Context,
        runtime: &Runtime,
        session: &Engine,
        selection: &Selection,
        plan: Plan,
    ) {
        self.detail = None;
        self.viewer.clear();
        let selected = plan.configured.then(|| self.config.selected.clone());
        let queue: Vec<Item> =
            plan::queue(&self.items, &plan.scope, &self.tags, selected.as_deref())
                .into_iter()
                .cloned()
                .collect();
        // The previous run hands its variables back before this one reads
        // them.
        self.run = None;
        let (tx, rx) = mpsc::channel();
        // Like Bruno's runner, a run shares the session's cookies and starts
        // from its runtime variables.
        let (engine, vars) = session.for_run();
        let root = self.root.clone();
        let selection = selection.clone();
        let ctx = ctx.clone();
        let delay = plan.delay;
        let task = runtime.spawn({
            let queue = queue.clone();
            async move {
                run_queue(&engine, &root, &selection, queue, delay, |msg| {
                    let sent = tx.send(msg).is_ok();
                    ctx.request_repaint();
                    sent
                })
                .await;
            }
        });
        self.run = Some(Run {
            task: Some(task),
            rx,
            queue,
            entries: Vec::new(),
            ended: false,
            plan,
            vars: Some(vars),
            status_text: None,
        });
    }

    /// Run the whole collection as the Runner tab does, for tests.
    #[cfg(test)]
    pub(crate) fn run_all(&mut self, runtime: &Runtime, session: &Engine) {
        self.run_configured(&Context::default(), runtime, session, &Selection::default());
    }

    /// "Run {n} Request(s)": the selected requests of the whole collection
    /// in configured order.
    fn run_configured(
        &mut self,
        ctx: &Context,
        runtime: &Runtime,
        session: &Engine,
        selection: &Selection,
    ) {
        let plan = Plan {
            scope: Scope {
                folder: None,
                recursive: true,
            },
            delay: plan::delay_ms(&self.config.delay),
            configured: true,
        };
        self.config.touch();
        self.start(ctx, runtime, session, selection, plan);
    }

    /// "Run Again": the last run's requests with the current tags.
    fn run_again(
        &mut self,
        ctx: &Context,
        runtime: &Runtime,
        session: &Engine,
        selection: &Selection,
    ) {
        if let Some(plan) = self.run.as_ref().map(|run| run.plan.clone()) {
            self.start(ctx, runtime, session, selection, plan);
        }
    }

    /// "Cancel Execution": stop at once. The request on its way ends as
    /// failed, one waiting for its delay as skipped, as in Bruno.
    pub fn cancel(&mut self) {
        self.poll();
        let Some(run) = &mut self.run else { return };
        if run.ended {
            return;
        }
        run.end();
        for entry in &mut run.entries {
            match entry.verdict.status {
                Status::Running => {
                    entry.verdict.status = Status::Error(CANCELLED_REQUEST.into());
                }
                Status::Queued => entry.verdict.status = Status::Skipped(CANCELLED_RUN.into()),
                _ => {}
            }
        }
    }

    /// Whether the last run's results are kept, for tests.
    #[cfg(test)]
    pub(crate) fn has_results(&self) -> bool {
        self.run.is_some()
    }

    /// Drop the last run's results, keeping the tags and configuration.
    pub fn forget_results(&mut self) {
        self.run = None;
        self.detail = None;
        self.viewer.clear();
    }

    /// "Reset": forget the results, tags, selection, order and delay.
    fn reset(&mut self) {
        self.run = None;
        self.detail = None;
        self.viewer.clear();
        self.tags = Tags::default();
        self.config.clear(&self.items, &self.tags);
        // Bruno keeps the result filter: it is the page's own state.
        self.pickers = Default::default();
    }

    fn poll(&mut self) {
        let Some(run) = &mut self.run else { return };
        if run.ended {
            return;
        }
        let viewer = &mut self.viewer;
        let detail = self.detail;
        loop {
            match run.rx.try_recv() {
                Ok(Msg::Queued(i)) => {
                    if let Some(item) = run.queue.get(i) {
                        run.entries.push(Entry {
                            item: item.clone(),
                            verdict: Verdict {
                                status: Status::Queued,
                                tests_failed: false,
                            },
                            reply: None,
                            trace: None,
                            skipped_tests: Vec::new(),
                        });
                    }
                }
                Ok(Msg::Running(i)) => {
                    if let Some(entry) = run.entries.get_mut(i) {
                        entry.verdict.status = Status::Running;
                    }
                }
                Ok(Msg::Skipped(i, text, tests)) => {
                    if let Some(entry) = run.entries.get_mut(i) {
                        entry.verdict.status = Status::Skipped(text);
                        entry.skipped_tests = tests;
                    }
                }
                Ok(Msg::Stopped) => run.status_text = Some(RUN_TERMINATED.into()),
                Ok(Msg::Traced(i, outcome)) => {
                    if detail == Some(i) {
                        viewer.show_result(Some(&outcome));
                    }
                    if let Some(entry) = run.entries.get_mut(i) {
                        entry.trace = Some(outcome);
                    }
                }
                Ok(Msg::Done(i, result)) => {
                    if let Some(entry) = run.entries.get_mut(i) {
                        match *result {
                            Ok(mut reply) => {
                                add_script_errors(&mut reply);
                                entry.verdict = Verdict {
                                    status: Status::Completed,
                                    tests_failed: tests_failed(&reply),
                                };
                                entry.reply = Some(Box::new(reply));
                            }
                            Err(error) => {
                                entry.verdict.status = Status::Error(format!("{error:#}"));
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    run.end();
                    break;
                }
            }
        }
    }
}

/// Send the queue in order, as Bruno's runner: WebSocket and gRPC requests
/// are skipped, the delay waits before every sent request but the first,
/// and a failed request or test does not stop the run. `report` returns
/// false once nobody listens.
async fn run_queue(
    engine: &Engine,
    root: &Path,
    selection: &Selection,
    queue: Vec<Item>,
    delay: u64,
    mut report: impl FnMut(Msg) -> bool,
) {
    let mut first = true;
    for (index, item) in queue.into_iter().enumerate() {
        if !report(Msg::Queued(index)) {
            return;
        }
        // Bruno's own text for gRPC. Its runner skips only gRPC and hands a
        // WebSocket request to its HTTP path; this skips it too, worded the
        // same way.
        let skipped = match item.kind {
            Kind::Grpc => Some("gRPC request skipped"),
            Kind::WebSocket => Some("WebSocket request skipped"),
            Kind::Http | Kind::Graphql => None,
        };
        if let Some(text) = skipped {
            if !report(Msg::Skipped(index, text.into(), Vec::new())) {
                return;
            }
            continue;
        }
        if !first && delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        first = false;
        if !report(Msg::Running(index)) {
            return;
        }
        // Each result keeps its own timeline, as Bruno's run items do.
        let recorder = crate::response::timeline::Recorder::default();
        let mut traced = engine.clone();
        traced.trace = Some(recorder.clone());
        let result = execute(&traced, root, item.path, selection).await;
        // Bruno's runner: a pre-request `bru.runner.skipRequest()` marks the
        // request skipped and goes on; a stop it asked for is dropped.
        let skipped = result
            .as_ref()
            .err()
            .and_then(|error| error.downcast_ref::<crate::engine::RequestSkipped>());
        if let Some(skip) = skipped {
            let tests = skip.pre_tests.clone();
            if let Some(run) = &engine.run {
                run.take_stop();
            }
            if !report(Msg::Skipped(index, SKIPPED_BY_SCRIPT.into(), tests)) {
                return;
            }
            continue;
        }
        let outcome = match &result {
            Ok(reply) => recorder.finish(Ok(reply), None),
            Err(error) => recorder.finish(
                Err(&format!("{error:#}")),
                crate::engine::pre_request_error(error).as_deref(),
            ),
        };
        if !report(Msg::Traced(index, Box::new(outcome))) {
            return;
        }
        if !report(Msg::Done(index, Box::new(result))) {
            return;
        }
        // `bru.runner.stopExecution()` in any script of this request ends
        // the run once it is done, as Bruno's "collection run was
        // terminated!".
        if engine
            .run
            .as_ref()
            .is_some_and(crate::engine::RunControl::take_stop)
        {
            report(Msg::Stopped);
            return;
        }
    }
}
