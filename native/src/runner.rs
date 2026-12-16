use crate::{
    engine::Engine,
    query,
    theme::*,
    workspace::{Selection, Tree},
};
use anyhow::Result;
use bruno_files::Document;
use eframe::egui::*;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};
use tokio::{runtime::Runtime, task::JoinHandle};

struct Entry {
    path: PathBuf,
    enabled: bool,
    interactive: Option<&'static str>,
    result: Option<Result<Summary>>,
}

struct Summary {
    status: u16,
    millis: u128,
    failed: bool,
    log: String,
}

struct Run {
    task: JoinHandle<()>,
    results: mpsc::Receiver<(usize, Result<Summary>)>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub struct Runner {
    root: PathBuf,
    selection: Selection,
    entries: Vec<Entry>,
    run: Option<Run>,
    error: Option<String>,
    /// The folder the runner was opened for, relative to the collection.
    scope: Option<String>,
}

async fn execute(
    engine: &Engine,
    root: &Path,
    path: PathBuf,
    selection: &Selection,
) -> Result<Summary> {
    let source = path.clone();
    let mut request =
        tokio::task::spawn_blocking(move || Document::open(&source).map(|doc| doc.request))
            .await??;
    query::on_open(&mut request);
    let reply = engine
        .send(
            request,
            Some(root.to_owned()),
            Some(path),
            selection.clone(),
        )
        .await?;
    Ok(Summary {
        status: reply.status,
        millis: reply.elapsed.as_millis(),
        failed: reply.failed,
        log: reply.report,
    })
}

impl Runner {
    pub fn new(root: &Path, tree: &Tree, selection: &Selection) -> Self {
        let entries = tree
            .rows
            .iter()
            .filter(|row| !row.directory)
            .map(|row| Entry {
                path: row.path.clone(),
                enabled: false,
                interactive: None,
                result: None,
            })
            .collect();
        Self {
            root: root.to_owned(),
            selection: selection.clone(),
            entries,
            run: None,
            error: None,
            scope: None,
        }
    }

    /// A runner for the requests in `folder` and its subfolders, all
    /// selected.
    pub fn for_folder(root: &Path, tree: &Tree, selection: &Selection, folder: &Path) -> Self {
        let mut runner = Self::new(root, tree, selection);
        runner
            .entries
            .retain(|entry| entry.path.starts_with(folder));
        for entry in &mut runner.entries {
            entry.enabled = true;
        }
        runner.scope = folder
            .strip_prefix(root)
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        runner
    }

    // Run only when opening the runner, off the UI thread. The collection
    // tree otherwise needs directory entries only, even for large projects.
    pub fn check_protocols(&mut self) {
        for entry in &mut self.entries {
            entry.interactive = match Document::open(&entry.path) {
                Err(bruno_files::Error::WebSocket) => Some("WebSocket"),
                Err(bruno_files::Error::Grpc) => Some("gRPC"),
                _ => None,
            };
            // Interactive requests open in their own page and never run here.
            entry.enabled &= entry.interactive.is_none();
        }
    }

    fn start(&mut self, ctx: Context, runtime: &Runtime, session: &Engine) -> Result<()> {
        // Each run starts with a fresh cookie jar and runtime variables.
        let engine = session.for_run()?;
        let root = self.root.clone();
        let selection = self.selection.clone();
        let mut queue = vec![];
        for (index, entry) in self.entries.iter_mut().enumerate() {
            entry.result = None;
            if entry.enabled && entry.interactive.is_none() {
                queue.push((index, entry.path.clone()));
            }
        }
        let (tx, results) = mpsc::channel();
        let task = runtime.spawn(async move {
            for (index, path) in queue {
                let result = execute(&engine, &root, path, &selection).await;
                let failed = result.as_ref().map_or(true, |summary| summary.failed);
                if tx.send((index, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
                if failed {
                    break;
                }
            }
        });
        self.run = Some(Run { task, results });
        Ok(())
    }

    fn poll(&mut self) {
        if let Some(run) = &self.run {
            loop {
                match run.results.try_recv() {
                    Ok((i, result)) => self.entries[i].result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.run = None;
                        break;
                    }
                }
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, runtime: &Runtime, session: &Engine) -> bool {
        self.poll();
        let running = self.run.is_some();
        let mut close = false;
        let dialog = Modal::new(Id::new("runner")).show(ctx, |ui| {
            ui.set_width(620.);
            ui.heading("Collection runner");
            if let Some(scope) = &self.scope {
                ui.label(RichText::new(format!("Folder    {scope}")).color(MUTED));
            }
            ui.label(format!(
                "Environment    {}      Dotenv    {}",
                self.selection.environment.as_deref().unwrap_or("None"),
                self.selection.dotenv.as_deref().unwrap_or(".env")
            ));
            ui.weak(
                "Runs saved requests in the order shown. Stops on a request error or failed test.",
            );
            ui.separator();
            let height = (ctx.screen_rect().height() * 0.56).max(160.);
            ScrollArea::vertical().max_height(height).show(ui, |ui| {
                for (i, entry) in self.entries.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        let short = entry.path.strip_prefix(&self.root).unwrap_or(&entry.path);
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                !running && entry.interactive.is_none(),
                                Checkbox::without_text(&mut entry.enabled),
                            );
                            ui.add_sized(
                                [405., 24.],
                                Label::new(short.to_string_lossy()).truncate(),
                            )
                            .on_hover_text(short.to_string_lossy());
                            if let Some(protocol) = entry.interactive {
                                ui.weak(format!("Open in {protocol}"));
                            }
                            match &entry.result {
                                Some(Ok(summary)) => {
                                    let color = if summary.failed { RED } else { GREEN };
                                    let mark = if summary.failed { "Failed" } else { "Done" };
                                    ui.colored_label(
                                        color,
                                        format!(
                                            "{mark}  ·  {}  ·  {} ms",
                                            summary.status, summary.millis
                                        ),
                                    )
                                    .on_hover_text(&summary.log);
                                }
                                Some(Err(error)) => {
                                    ui.colored_label(RED, "Error")
                                        .on_hover_text(format!("{error:#}"));
                                }
                                None => {}
                            }
                        });
                    });
                }
            });
            ui.separator();
            if let Some(error) = &self.error {
                ui.colored_label(RED, error);
            }
            ui.horizontal(|ui| {
                if running {
                    ui.spinner();
                    if ui.button("Cancel run").clicked() {
                        self.run = None;
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                } else {
                    let count = self.entries.iter().filter(|entry| entry.enabled).count();
                    if ui
                        .add_enabled(count > 0, Button::new(format!("Run selected ({count})")))
                        .clicked()
                    {
                        self.error = self
                            .start(ctx.clone(), runtime, session)
                            .err()
                            .map(|e| e.to_string());
                    }
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                }
            });
        });
        close || (!running && dialog.should_close())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruno_files::Request;
    use std::{fs, time::Duration};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[test]
    fn folder_runner_lists_and_selects_only_that_folders_requests() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("users").join("admin"))?;
        let request = Request::default();
        Document::create(&root.join("top.bru"), request.clone())?;
        Document::create(&root.join("users").join("list.bru"), request.clone())?;
        Document::create(&root.join("users").join("admin").join("get.bru"), request)?;
        fs::write(
            root.join("users").join("live.bru"),
            "meta {\n  type: grpc\n}\n",
        )?;
        let tree = Tree::scan(root)?;
        let mut runner =
            Runner::for_folder(root, &tree, &Selection::default(), &root.join("users"));
        runner.check_protocols();
        let listed: Vec<_> = runner
            .entries
            .iter()
            .map(|e| (e.path.strip_prefix(root).unwrap().to_owned(), e.enabled))
            .collect();
        assert_eq!(listed.len(), 3, "{listed:?}");
        assert!(listed.iter().all(|(p, _)| p.starts_with("users")));
        let enabled = |name: &str| listed.iter().any(|(p, on)| *on && p.ends_with(name));
        assert!(enabled("list.bru") && enabled("get.bru") && !enabled("live.bru"));
        assert_eq!(runner.scope.as_deref(), Some("users"));
        let all = Runner::new(root, &tree, &Selection::default());
        assert_eq!(all.entries.len(), 4);
        assert!(all.entries.iter().all(|e| !e.enabled));
        Ok(())
    }

    #[test]
    fn saved_requests_share_runtime_values_and_stop_on_failure() -> Result<()> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join(".env"), "USER=default")?;
        fs::write(root.join(".env.bob"), "USER=bob")?;
        let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
        let base = format!("http://{}", listener.local_addr()?);
        let server = runtime.spawn(async move {
            let mut requests = Vec::new();
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await?;
                let mut lines = BufReader::new(&mut socket).lines();
                requests.push(lines.next_line().await?.unwrap());
                while lines
                    .next_line()
                    .await?
                    .is_some_and(|line| !line.is_empty())
                {}
                socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n42",
                    )
                    .await?;
            }
            Ok::<_, anyhow::Error>(requests)
        });
        let mut request = Request {
            name: "first".into(),
            url: base.clone() + "/{{process.env.USER}}",
            post_script: "bru.setVar('id',res.getBody());".into(),
            ..Default::default()
        };
        Document::create(&root.join("1.bru"), request.clone())?;
        request.name = "second".into();
        request.url = base + "/items/{{id}}";
        request.post_script.clear();
        request.tests = "test('stop', () => expect(res.status).to.equal(404));".into();
        Document::create(&root.join("2.yml"), request)?;
        fs::write(root.join("3.bru"), "should never be read")?;
        let selection = Selection {
            environment: None,
            dotenv: Some(".env.bob".into()),
            ..Default::default()
        };
        fs::write(root.join("0.bru"), "meta {\n  type: grpc\n}\n")?;
        fs::write(root.join("0.yml"), "info:\n  type: websocket\n")?;
        let mut runner = Runner::new(root, &Tree::scan(root)?, &selection);
        runner.check_protocols();
        assert_eq!(runner.entries[0].interactive, Some("gRPC"));
        assert_eq!(runner.entries[1].interactive, Some("WebSocket"));
        for entry in &mut runner.entries {
            entry.enabled = true;
        }
        runner.start(Context::default(), &runtime, &Engine::new()?)?;
        let run = runner.run.as_ref().unwrap();
        let (index, first) = run.results.recv_timeout(Duration::from_secs(4))?;
        assert_eq!(index, 2);
        assert!(!first?.failed);
        let (index, second) = run.results.recv_timeout(Duration::from_secs(4))?;
        assert_eq!(index, 3);
        assert!(second?.failed);
        assert!(matches!(
            run.results.recv_timeout(Duration::from_secs(4)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(
            runtime.block_on(server)??,
            ["GET /bob HTTP/1.1", "GET /items/42 HTTP/1.1"]
        );
        Ok(())
    }
}
