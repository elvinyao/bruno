use super::*;
use std::{
    fs,
    time::{Duration, Instant, SystemTime},
};

#[derive(Default, PartialEq)]
pub(super) struct Files {
    names: Vec<String>,
    envs: Vec<String>,
    active: Fingerprint,
    viewed: EnvironmentStamps,
}

type Stamp = Option<(SystemTime, u64)>;
type EnvironmentStamps = Vec<(PathBuf, Stamp)>;

#[derive(Default, PartialEq)]
struct Fingerprint {
    dotenv: Stamp,
    environment: EnvironmentStamps,
    workspace: Option<(PathBuf, Stamp)>,
}

fn stamp(path: &Path) -> Stamp {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((meta.modified().ok()?, meta.len()))
}

fn environment_stamps(path: &Path, previous: &EnvironmentStamps) -> EnvironmentStamps {
    if previous.first().is_some_and(|(p, _)| p == path)
        && previous.iter().all(|(p, old)| stamp(p) == *old)
    {
        return previous.clone();
    }
    bruno_files::environment_inputs(path)
        .into_iter()
        .map(|p| {
            let current = stamp(&p);
            (p, current)
        })
        .collect()
}

impl Files {
    fn read(
        root: &Path,
        active: &str,
        environment: Option<&str>,
        previous: EnvironmentStamps,
        viewed: Option<&str>,
        previous_view: EnvironmentStamps,
    ) -> std::io::Result<Self> {
        let mut files = Self::default();
        if let Some(dir) = crate::workspace::workspace_dir(root) {
            let stamp = dir
                .join(".env")
                .symlink_metadata()
                .ok()
                .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
            files.active.workspace = Some((dir, stamp));
        }
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "environments" && entry.file_type()?.is_dir() {
                for item in fs::read_dir(entry.path())? {
                    let item = item?;
                    if item.file_type()?.is_file() && crate::workspace::is_request(&item.path()) {
                        let name = item.file_name().to_string_lossy().into_owned();
                        if environment == Some(name.as_str()) {
                            files.active.environment = environment_stamps(&item.path(), &previous);
                        } else if viewed == Some(name.as_str()) {
                            files.viewed = environment_stamps(&item.path(), &previous_view);
                        }
                        files.envs.push(name);
                    }
                }
            }
            if !bruno_files::valid_dotenv_name(&name) || !entry.file_type()?.is_file() {
                continue;
            }
            if name == active {
                let meta = entry.metadata()?;
                files.active.dotenv = Some((meta.modified()?, meta.len()));
            }
            files.names.push(name);
        }
        files.names.sort();
        files.envs.sort();
        Ok(files)
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    pub(super) last: Option<Instant>,
    pending: Option<u64>,
    active: Option<Fingerprint>,
    viewed: EnvironmentStamps,
}

impl Monitor {
    pub(super) fn invalidate_pending(&mut self) {
        self.pending = None;
        self.last = None;
    }

    pub(super) fn uses_environment(&self, active: &str, filename: &str) -> bool {
        active == filename
            || self.active.as_ref().is_some_and(|files| {
                files
                    .environment
                    .iter()
                    .any(|(path, _)| path.file_name() == Some(filename.as_ref()))
            })
    }
}

impl App {
    pub(super) fn workspace_root(&self) -> Option<&Path> {
        let (path, _) = self.monitor.active.as_ref()?.workspace.as_ref()?;
        Some(path)
    }

    pub(super) fn check_files(&mut self, ctx: &egui::Context) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.monitor.pending.is_some() {
            return;
        }
        let interval = Duration::from_secs(1);
        if let Some(elapsed) = self
            .monitor
            .last
            .map(|at| at.elapsed())
            .filter(|age| *age < interval)
        {
            ctx.request_repaint_after(interval - elapsed);
            return;
        }
        let name = self
            .selection
            .dotenv
            .clone()
            .unwrap_or_else(|| ".env".into());
        let environment = self.selection.environment.clone();
        let viewed = self.viewed_environment.clone();
        let previous_view = self.monitor.viewed.clone();
        let previous = self
            .monitor
            .active
            .as_ref()
            .map(|f| f.environment.clone())
            .unwrap_or_default();
        let id = self.next();
        self.monitor.pending = Some(id);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let _ = tx.send(Event::Files(
                id,
                Files::read(
                    &root,
                    &name,
                    environment.as_deref(),
                    previous,
                    viewed.as_deref(),
                    previous_view,
                ),
            ));
            ctx.request_repaint();
        });
    }

    pub(super) fn files_changed(&mut self, id: u64, result: std::io::Result<Files>) {
        if self.monitor.pending != Some(id) {
            return;
        }
        self.monitor.pending = None;
        self.monitor.last = Some(Instant::now());
        if let Ok(files) = result {
            self.sidebar.tree.dotenv = files.names;
            if self.sidebar.tree.environments != files.envs || self.monitor.viewed != files.viewed {
                self.env_editor.refresh();
            }
            self.monitor.viewed = files.viewed;
            self.sidebar.tree.environments = files.envs;
            if self
                .monitor
                .active
                .as_ref()
                .is_some_and(|prev| *prev != files.active)
            {
                self.env_editor.refresh();
                if let Err(err) = self.reset_session() {
                    self.error = Some(err.to_string());
                }
            }
            self.monitor.active = Some(files.active);
        }
    }

    pub(super) fn manage_env(&mut self) {
        if let Some(root) = &self.root {
            match crate::dotenv::Manager::new(root) {
                Ok(manager) => self.manager = Some(manager),
                Err(err) => self.error = Some(err.to_string()),
            }
        }
    }

    pub(super) fn apply_selection(&mut self, previous: Selection) {
        if self.selection == previous {
            return;
        }
        if previous.dotenv != self.selection.dotenv {
            if let Some(root) = &self.root {
                let name = self.selection.dotenv.as_deref().unwrap_or(".env");
                if !bruno_files::valid_dotenv_name(name)
                    || !root
                        .join(name)
                        .symlink_metadata()
                        .is_ok_and(|m| m.is_file())
                {
                    self.error = Some(format!(
                        "Could not select {name}. Choose an existing .env file in the collection."
                    ));
                    self.selection = previous;
                    return;
                }
            }
        }
        match self.reset_session() {
            Ok(()) => {
                self.monitor = Default::default();
                self.store();
            }
            Err(error) => {
                self.selection = previous;
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn select_environment(&mut self, ui: &mut Ui) {
        let tree = &self.sidebar.tree;
        let env = &mut self.selection.environment;
        let invalid = env.as_ref().is_some_and(|s| !tree.environments.contains(s));
        let title = env.as_deref().map(display_name).unwrap_or("No Environment");
        let picker = picker(ui, title, None, if invalid { RED } else { MUTED })
            .on_hover_text("Select environment");
        Popup::menu(&picker).width(190.).show(|ui| {
            ui.weak("Collection environments");
            ui.selectable_value(env, None, "No Environment");
            ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                for name in &tree.environments {
                    ui.selectable_value(env, Some(name.clone()), display_name(name))
                        .on_hover_text(name);
                }
            });
            ui.separator();
            if ui.button("Edit environments…").clicked() {
                self.page = Page::Overview;
                self.collection_section = collection::Section::Environments;
            }
        });
        let active = self
            .selection
            .dotenv
            .clone()
            .unwrap_or_else(|| ".env".to_string());
        let absent = !tree.dotenv.contains(&active);
        let missing = absent && active != ".env";
        let empty = absent && !missing;
        let icon = if missing {
            Icon::AlertTriangle
        } else {
            Icon::Key
        };
        let color = if missing {
            RED
        } else if empty {
            MUTED
        } else {
            INK
        };
        let key = self::picker(ui, &active, Some(icon), color).on_hover_text(if missing {
            format!("{active} (missing)")
        } else if empty {
            "This collection has no .env file".into()
        } else {
            format!("Use {active} for {{{{process.env.*}}}}")
        });
        let mut manage = false;
        Popup::menu(&key).width(204.).show(|ui| {
            ui.weak(".env file in use");
            if tree.dotenv.is_empty() {
                ui.weak("No .env files yet");
            }
            if missing {
                ui.colored_label(RED, format!("{active} (missing)"));
            }
            ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                for name in &tree.dotenv {
                    let selected = &active == name;
                    let row = ui.selectable_label(selected, name);
                    if selected {
                        Icon::Check.paint(ui, row.rect.right_center() - vec2(12., 0.), 15., GREEN);
                    }
                    if row.clicked() {
                        self.selection.dotenv = (name != ".env").then(|| name.clone());
                    }
                }
            });
            ui.separator();
            manage = ui.button("Manage .env files").clicked();
        });
        if manage {
            self.manage_env();
        }
    }
}

fn display_name(name: &str) -> &str {
    Path::new(name)
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or(name)
}

fn picker(ui: &mut Ui, label: &str, icon: Option<Icon>, color: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(12.), color);
    let left = if icon.is_some() { 28. } else { 9. };
    let max_label = (ui.clip_rect().width() * 0.17).clamp(80., 140.);
    let width = galley.size().x.min(max_label) + left + 23.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
    let border = if color == RED {
        RED
    } else if response.hovered() {
        MUTED
    } else {
        EDGE
    };
    if response.hovered() {
        ui.painter().rect_filled(rect, 6, RAIL);
    }
    ui.painter()
        .rect_stroke(rect, 6, Stroke::new(1_f32, border), StrokeKind::Inside);
    if let Some(icon) = icon {
        icon.paint(ui, rect.left_center() + vec2(15., 0.), 15., color);
    }
    let p = rect.left_center() + vec2(left, -galley.size().y / 2.);
    ui.painter_at(Rect::from_min_max(rect.min, rect.max - vec2(20., 0.)))
        .galley(p, galley, color);
    Icon::ChevronDown.paint(ui, rect.right_center() - vec2(12., 0.), 12., color);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_to_viewed_parent_refresh_the_editor_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        let envs = root.path().join("environments");
        fs::create_dir(&envs)?;
        fs::write(envs.join("local.bru"), "vars {\n}\n")?;
        fs::write(envs.join("qa.bru"), "extends: base\nvars {\n}\n")?;
        fs::write(envs.join("base.bru"), "vars {\n}\n")?;
        let poll = |previous| {
            Files::read(
                root.path(),
                ".env",
                Some("local.bru"),
                vec![],
                Some("qa.bru"),
                previous,
            )
        };
        let before = poll(vec![])?;
        fs::write(envs.join("base.bru"), "vars {\n  host: staging\n}\n")?;
        let after = poll(before.viewed.clone())?;
        assert_ne!(before.viewed, after.viewed);
        assert!(before.active == after.active);
        Ok(())
    }

    #[test]
    fn refreshes_on_parent_change_and_chain_repair_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        let envs = root.path().join("environments");
        fs::create_dir(&envs)?;
        fs::write(envs.join("qa.bru"), "extends: base\nvars {\n}\n")?;
        let poll =
            |previous| Files::read(root.path(), ".env", Some("qa.bru"), previous, None, vec![]);
        let missing = poll(vec![])?.active;
        fs::write(envs.join("base.bru"), "vars {\n  host: test\n}\n")?;
        let repaired = poll(missing.environment.clone())?.active;
        assert!(missing != repaired);
        fs::write(envs.join("other.bru"), "vars {\n}\n")?;
        assert!(poll(repaired.environment.clone())?.active == repaired);
        fs::write(envs.join("base.bru"), "vars {\n  host: staging\n}\n")?;
        let modified = poll(repaired.environment.clone())?.active;
        assert!(modified != repaired);
        fs::remove_file(envs.join("base.bru"))?;
        assert!(poll(modified.environment)?.active == missing);
        Ok(())
    }
}
