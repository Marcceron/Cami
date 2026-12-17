//! Native code workspace. The editor is Rust/egui; the user's project runs in their browser.
mod editing;
mod publish;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use egui::{Context, TextEdit};
use figcraft_engine::file_access as fa;
use serde_json::{Value, json};

use crate::{FigApp, i18n::tr};

#[derive(Default)]
pub struct Workspace {
    pub open: bool,
    owner: Option<u64>,
    linked: Option<String>,
    code: bool,
    publishing: publish::Publish,
    tools: editing::Tools,
    status: String,
    pub resources: bool,
    pub image: bool,
    name: String,
    path: Option<String>,
    files: Vec<String>,
    file: Option<String>,
    text: String,
    saved: String,
    new_file: String,
    new_folder: String,
    prompt: String,
    query: String,
    error: Option<String>,
    report: Option<Value>,
    image_prompt: String,
    job: Option<Receiver<std::result::Result<Preview, String>>>,
    preview: Option<Preview>,
    output: Option<Receiver<std::result::Result<String, String>>>,
    built: Option<String>,
    build_output: String,
}

struct Preview {
    child: Child,
    path: PathBuf,
    url: String,
    started: Instant,
    opened: bool,
}
impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Workspace {
    pub(crate) fn dirty(&self) -> bool {
        self.text != self.saved
    }
    pub fn inspect(&self) -> Value {
        json!({"open":self.open,"file":self.file,"dirty":self.dirty(),"installing":self.job.is_some(),"preview":self.preview.as_ref().map(|p|&p.url),"error":self.error,"flows":self.report})
    }
    fn result(&mut self, r: std::result::Result<Value, figcraft_engine::EngineError>) -> Option<Value> {
        match r {
            Ok(v) => {
                self.error = None;
                Some(v)
            }
            Err(e) => {
                self.error = Some(e.to_string());
                None
            }
        }
    }
    fn sync_project(&mut self, requested: &str) -> String {
        if let Some(previous) = &self.path
            && previous != requested
            && self.dirty()
        {
            self.error = Some(tr("The selected project changed. Save or discard this project's code before switching.").into());
            return previous.clone();
        }
        if self.path.as_deref() != Some(requested) {
            self.files.clear();
            self.file = None;
            self.text.clear();
            self.saved.clear();
            self.report = None;
            self.preview = None;
            self.path = Some(requested.to_string());
        }
        requested.to_string()
    }
    fn refresh(&mut self, app: &mut FigApp, path: &str) {
        if let Some(v) = self.result(app.session.execute("project.files", &json!({"path":path}))) {
            self.files = v["files"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
        }
    }
    fn load(&mut self, app: &mut FigApp, path: &str, file: &str) {
        if self.dirty() {
            self.error = Some(tr("Save or discard your code changes before opening another file.").into());
            return;
        }
        if let Some(v) = self.result(app.session.execute("project.read", &json!({"path":path,"file":file}))) {
            self.text = v["text"].as_str().unwrap_or_default().into();
            self.saved = self.text.clone();
            self.file = Some(file.into());
            self.tools.reset();
        }
    }
    fn save(&mut self, app: &mut FigApp, path: &str) {
        let Some(file) = &self.file else { return };
        if self.result(app.session.execute("project.write", &json!({"path":path,"file":file,"text":self.text,"expected":self.saved}))).is_some() {
            self.saved = self.text.clone();
            self.built = None;
        }
    }
    fn poll(&mut self, app: &mut FigApp, ctx: &Context) {
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(Ok(preview)) => {
                    self.job = None;
                    self.preview = Some(preview);
                }
                Ok(Err(e)) => {
                    self.job = None;
                    self.error = Some(e);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.error = Some(tr("The preview worker stopped unexpectedly.").into());
                }
                _ => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                }
            }
        }
        if let Some(p) = &mut self.preview {
            match p.child.try_wait() {
                Ok(Some(status)) => {
                    self.error = Some(format!("{} {status}", tr("Local preview stopped.")));
                    self.preview = None;
                }
                Ok(None) => {
                    if !p.opened && p.started.elapsed() > Duration::from_secs(2) {
                        // Do not open a page until the owned server actually responds.
                        if ready(&p.url) {
                            app.services.open_url(&p.url);
                            p.opened = true;
                        } else if p.started.elapsed() > Duration::from_secs(30) {
                            self.error = Some(tr("Preview did not become ready. Check the project output.").into());
                            self.preview = None;
                        }
                    }
                    ctx.request_repaint_after(Duration::from_millis(300));
                }
                Err(e) => {
                    self.error = Some(e.to_string());
                    self.preview = None;
                }
            }
        }
        if let Some(job) = &self.output {
            if let Ok(result) = job.try_recv() {
                self.output = None;
                match result {
                    Ok(s) => {
                        self.built = self.path.clone();
                        self.status = tr("Build succeeded").into();
                        self.build_output = s;
                    }
                    Err(e) => {
                        self.status = tr("Build failed").into();
                        self.build_output = e;
                        self.error = Some(tr("Build failed").into());
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
        }
    }
}

fn ready(url: &str) -> bool {
    use std::io::{Read, Write};
    let Some(port) = url.rsplit(':').next().and_then(|s| s.trim_end_matches('/').parse::<u16>().ok()) else { return false };
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(20)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_millis(20)));
    if s.write_all(b"GET / HTTP/1.0\r\nHost: localhost\r\n\r\n").is_err() {
        return false;
    }
    let mut bytes = [0; 32];
    s.read(&mut bytes).is_ok_and(|n| String::from_utf8_lossy(&bytes[..n]).contains("200"))
}

fn npm() -> PathBuf {
    for p in ["/opt/homebrew/bin/npm", "/usr/local/bin/npm"] {
        if Path::new(p).is_file() {
            return PathBuf::from(p);
        }
    }
    PathBuf::from(if cfg!(windows) { "npm.cmd" } else { "npm" })
}

fn command(path: &Path) -> Command {
    let npm = npm();
    let mut c = Command::new(&npm);
    c.current_dir(path).stdin(Stdio::null());
    // Finder-launched macOS apps often do not inherit the Node installation's PATH.
    if let Some(parent) = npm.parent().filter(|p| !p.as_os_str().is_empty()) {
        let mut paths = vec![parent.to_path_buf()];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        if let Ok(path) = std::env::join_paths(paths) {
            c.env("PATH", path);
        }
    }
    c
}

fn start(w: &mut Workspace, path: &str, ctx: &Context, install: bool) {
    if w.job.is_some() || w.preview.is_some() {
        return;
    }
    let port = match std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()) {
        Ok(a) => a.port(),
        Err(e) => {
            w.error = Some(e.to_string());
            return;
        }
    };
    let path = PathBuf::from(path);
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    w.build_output = format!("http://127.0.0.1:{port}/");
    let spawned = std::thread::Builder::new().name("cami-local-preview".into()).spawn(move || {
        let run = || -> std::result::Result<Child, String> {
            let log = std::fs::File::create(path.join(".cami-preview.log")).map_err(|e| e.to_string())?;
            if install {
                let status = command(&path)
                    .args(["install", "--ignore-scripts", "--no-audit", "--no-fund"])
                    .stdout(log.try_clone().map_err(|e| e.to_string())?)
                    .stderr(log.try_clone().map_err(|e| e.to_string())?)
                    .status()
                    .map_err(|e| format!("Node.js/npm: {e}"))?;
                if !status.success() {
                    return Err(format!("Dependency installation failed ({status}); read .cami-preview.log"));
                }
            }
            // Invoke the installed tool directly, never an arbitrary package.json script.
            let vite = path.join("node_modules/vite/bin/vite.js");
            if !vite.is_file() {
                return Err("Install dependencies before starting the preview".into());
            }
            let npm = npm();
            let node = npm
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.join(if cfg!(windows) { "node.exe" } else { "node" }))
                .unwrap_or_else(|| PathBuf::from("node"));
            let mut c = Command::new(node);
            c.current_dir(&path).stdin(Stdio::null());
            // npm exec --offline can use only the installed Vite; no unprompted network fetch.
            c.arg(vite).args(["--host", "127.0.0.1", "--strictPort", "--port", &port.to_string()]);
            c.stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log).spawn().map_err(|e| e.to_string())
        };
        let _ = tx.send(run().map(|child| Preview { child, path, url: format!("http://127.0.0.1:{port}/"), started: Instant::now(), opened: false }));
        ctx.request_repaint();
    });
    match spawned {
        Ok(_) => {
            w.job = Some(rx);
            w.error = None;
        }
        Err(e) => w.error = Some(e.to_string()),
    }
}

/// A close request returns the person to the unsaved code rather than discarding it.
pub(crate) fn hold_close(app: &mut FigApp, ctx: &Context) -> bool {
    if !app.ui.code_project.dirty() {
        return false;
    }
    app.ui.code_project.open = true;
    app.ui.code_project.error = Some(tr("Save or discard your code changes before closing Cami.").into());
    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    ctx.request_repaint();
    true
}

pub fn show(app: &mut FigApp, ctx: &Context) {
    let mut w = std::mem::take(&mut app.ui.code_project);
    w.poll(app, ctx);
    if !app.session.ds().is_ok_and(|d| w.owner == Some(d.uid)) {
        w.publishing.open = false;
    }
    if w.built != w.linked {
        w.publishing.open = false;
    }
    w.publishing.show(ctx, w.linked.as_deref().unwrap_or_default(), w.dirty() || w.output.is_some() || w.job.is_some());
    if w.open && !(w.code && app.session.ds().is_ok_and(|d| w.owner == Some(d.uid))) {
        workspace(&mut w, app, ctx);
    }
    if w.resources {
        resources(&mut w, app, ctx);
    }
    if w.image {
        image(&mut w, app, ctx);
    }
    app.ui.code_project = w;
}

fn workspace(w: &mut Workspace, app: &mut FigApp, ctx: &Context) {
    let mut open = true;
    if w.name.is_empty() {
        w.name = "cami-web".into();
    }
    egui::Window::new(tr("Code workspace")).id(egui::Id::unique("cami_code_workspace")).open(&mut open).default_size(egui::vec2(1100., 720.)).show(
        ctx,
        |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| contents(w, app, ctx, ui));
        },
    );
    w.open = open;
}
fn contents(w: &mut Workspace, app: &mut FigApp, ctx: &Context, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Project folder name"));
        ui.add(TextEdit::singleline(&mut w.name).desired_width(140.));
        if ui.button(tr("Create project…")).clicked() {
            choose_create(app, w);
        }
        if ui.add_enabled(!w.dirty() && w.job.is_none() && w.output.is_none(), egui::Button::new(tr("Open project…"))).clicked() {
            choose_open(app);
        }
        if ui.button(tr("Icons and fonts")).clicked() {
            w.resources = true;
        }
    });
    let Some(path) = (if w.owner.is_some() && w.code { w.linked.clone() } else { app.session.prefs.code_project.clone() }) else {
        if let Some(e) = &w.error {
            ui.label(e);
        }
        ui.label(tr("Create a React and TypeScript project from the current page. You choose where its folder is saved."));
        return;
    };
    let path = w.sync_project(&path);
    ui.horizontal_wrapped(|ui| {
        ui.label(&path);
        if ui.button(tr("Show in folder")).clicked() {
            app.services.reveal_path(Path::new(&path));
        }
        if ui.button(tr("Refresh files")).clicked() {
            w.refresh(app, &path);
        }
    });
    ui.horizontal_wrapped(|ui| {
        let busy = w.job.is_some() || w.preview.is_some();
        if ui.add_enabled(!busy, egui::Button::new(tr("Install dependencies and preview"))).clicked() {
            start(w, &path, ctx, true);
        }
        if ui.add_enabled(!busy, egui::Button::new(tr("Preview locally"))).clicked() {
            start(w, &path, ctx, false);
        }
        if ui.add_enabled(w.preview.is_some(), egui::Button::new(tr("Stop preview"))).clicked() {
            w.preview = None;
        }
        if !w.code && ui.add_enabled(w.output.is_none() && !w.dirty(), egui::Button::new(tr("Build project"))).clicked() {
            build(w, &path, ctx);
        }
        if ui.button(tr("Compare design flows")).clicked() {
            w.report = w.result(app.session.execute("project.flows", &json!({"path":path})));
        }
        if w.job.is_some() || w.output.is_some() {
            ui.spinner();
            ui.label(tr("Working…"));
        }
    });
    ui.label(tr(
        "Dependencies are downloaded only when you choose Install dependencies and preview. Preview opens in your browser on this computer.",
    ));
    if w.files.is_empty() {
        w.refresh(app, &path);
    }
    editor(w, app, ui, &path);
    ui.separator();
    if w.owner.is_none() {
        ui.label(tr("Ask the agent to improve this project"));
        ui.add(TextEdit::multiline(&mut w.prompt).desired_rows(2).hint_text(tr("Describe the code change…")));
        if ui.add_enabled(!w.prompt.trim().is_empty(), egui::Button::new(tr("Ask AI about project"))).clicked() {
            if w.dirty() {
                w.error = Some(tr("Save or discard your code changes before asking the agent to edit this file.").into());
            } else {
                let prompt = format!(
                    "Work on the Cami React/TypeScript project at {path:?}. Use project.files, project.read, project.write (with expected original text), and project.flows through run_command. Preserve data-cami-id, component text overrides, and every original interaction in src/cami-flows.json. Inspect pending behaviours and implement them rather than removing warnings. Never overwrite files changed by the user. Report which checks actually ran. Request: {}",
                    w.prompt
                );
                crate::chat::ask(app, Some(&prompt));
                w.open = false;
            }
        }
    }
    if let Some(report) = &w.report {
        if report["implementationContractChanged"] == true {
            ui.label(tr("The project's flow contract was edited. Review its interactions before relying on this implementation."));
        }
        ui.label(if report["designChanged"] == true {
            tr("Design flows have changed. Ask the agent to update the implementation.")
        } else {
            tr("Design flow contract matches the saved source. Browser testing is still required.")
        });
        for p in report["current"]["pending"].as_array().into_iter().flatten() {
            ui.label(p["reason"].as_str().unwrap_or_default());
        }
    }
    if let Some(e) = &w.error {
        let response = ui.label(e);
        crate::a11y::status(&response, tr("Project status"), e);
    }
    if !w.build_output.is_empty() {
        egui::CollapsingHeader::new(tr("Project output")).show(ui, |ui| {
            ui.label(&w.build_output);
        });
    }
    if let Some(p) = &w.preview {
        ui.label(&p.url);
        if let Ok(bytes) = fa::read_capped(p.path.join(".cami-preview.log"), 256 * 1024) {
            egui::CollapsingHeader::new(tr("Preview output")).show(ui, |ui| {
                ui.monospace(String::from_utf8_lossy(&bytes));
            });
        }
    }
}

fn editor(w: &mut Workspace, app: &mut FigApp, ui: &mut egui::Ui, path: &str) {
    ui.horizontal_top(|ui| {
        let width = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width((width * 0.26).clamp(130., 235.));

            ui.label(tr("Project files"));
            ui.add(TextEdit::singleline(&mut w.tools.filter).hint_text(tr("Filter files")));
            egui::ScrollArea::vertical().id_salt("cami_project_files").max_height(240.).show(ui, |ui| {
                let filter = w.tools.filter.to_lowercase();
                for file in w.files.clone().into_iter().filter(|f| f.to_lowercase().contains(&filter)) {
                    if ui.selectable_label(w.file.as_deref() == Some(&file), &file).clicked() {
                        w.load(app, path, &file);
                    }
                }
            });
            ui.add(TextEdit::singleline(&mut w.new_folder).hint_text(tr("New folder relative path…")));
            if ui.button(tr("Create project folder")).clicked() {
                w.result(app.session.execute("project.mkdir", &json!({"path":path,"directory":w.new_folder})));
            }
            ui.add(TextEdit::singleline(&mut w.new_file).hint_text(tr("New file relative path…")));
            if ui.button(tr("Create text file")).clicked()
                && w.result(app.session.execute("project.write", &json!({"path":path,"file":w.new_file,"text":"","expected":null}))).is_some()
            {
                w.refresh(app, path);
            }
        });
        ui.separator();
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.label(w.file.as_deref().unwrap_or(tr("Select a project file")));
            if w.file.is_some() {
                let read_only = w.file.as_deref() == Some("cami.project.json") || w.file.as_deref() == Some("package-lock.json");
                editing::editor(w, app, ui, path, read_only);
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(w.dirty() && !read_only, egui::Button::new(tr("Save code file"))).clicked() {
                        w.save(app, path);
                    }
                    if ui.button(tr("Discard code changes")).clicked() {
                        w.text = w.saved.clone();
                    }
                    if ui.button(tr("Reload from disk")).clicked() {
                        let file = w.file.clone();
                        if let Some(f) = file {
                            w.load(app, path, &f);
                        }
                    }
                    if w.dirty() {
                        ui.label(tr("Unsaved changes"));
                    }
                });
            }
        });
    });
}

fn choose_create(app: &mut FigApp, w: &mut Workspace) {
    if w.dirty() || w.job.is_some() || w.output.is_some() {
        w.error = Some(tr("Finish the current operation and save your code first.").into());
        return;
    }
    let name = w.name.clone();
    app.pick_folder(tr("Choose where to save the new code project"), move |app, parent| {
        match app.session.execute("project.create", &json!({"parent":parent,"name":name})) {
            Ok(_) => {
                app.ui.code_project.path = None;
                app.ui.code_project.files.clear();
                app.ui.code_project.file = None;
                app.ui.code_project.text.clear();
                app.ui.code_project.saved.clear();
                app.ui.code_project.preview = None;
                app.ui.code_project.report = None;
                let w = &mut app.ui.code_project;
                if w.owner.is_some() {
                    w.built = None;
                    w.linked = app.session.prefs.code_project.clone();
                    w.code = false;
                    w.status = tr("Site created").into();
                }
                w.open = w.owner.is_none();
                app.save_prefs();
            }
            Err(e) => app.ui.code_project.error = Some(e.to_string()),
        }
    });
}

fn choose_open(app: &mut FigApp) {
    app.pick_folder(tr("Choose an existing Cami code project"), |app, path| match app.session.execute("project.files", &json!({"path":path})) {
        Ok(v) => {
            app.session.prefs.code_project = Some(v["path"].as_str().unwrap_or_default().to_string());
            let w = &mut app.ui.code_project;
            w.path = app.session.prefs.code_project.clone();
            if w.owner.is_some() {
                w.built = None;
                w.linked = w.path.clone();
                w.status = tr("Project connected").into();
            }
            w.preview = None;
            w.files = v["files"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
            w.file = None;
            w.text.clear();
            w.saved.clear();
            w.report = None;
            w.error = None;
            app.save_prefs();
        }
        Err(e) => app.ui.code_project.error = Some(e.to_string()),
    });
}

fn build(w: &mut Workspace, path: &str, ctx: &Context) {
    w.built = None;
    w.sync_project(path);
    w.publishing.open = false;
    w.error = None;
    w.build_output.clear();
    let path = PathBuf::from(path);
    let ctx = ctx.clone();
    let (tx, rx) = channel();
    match std::thread::Builder::new().name("cami-project-build".into()).spawn(move || {
        let result = command(&path).args(["run", "build"]).output().map_err(|e| e.to_string()).and_then(|o| {
            let log = format!("{}\n{}\n{}", o.status, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            if o.status.success() { Ok(log) } else { Err(log) }
        });
        let _ = tx.send(result);
        ctx.request_repaint();
    }) {
        Ok(_) => w.output = Some(rx),
        Err(e) => w.error = Some(e.to_string()),
    }
}

fn resources(w: &mut Workspace, app: &mut FigApp, ctx: &Context) {
    let mut open = true;
    egui::Window::new(tr("Icons and fonts")).id(egui::Id::unique("cami_resources")).open(&mut open).default_size(egui::vec2(700., 600.)).show(
        ctx,
        |ui| {
            egui::CollapsingHeader::new(tr("Icon libraries")).default_open(true).show(ui, |ui| {
                crate::icons_panel::show(app, ui);
            });
            ui.separator();
            ui.heading(tr("Google Fonts"));
            ui.add(TextEdit::singleline(&mut w.query).hint_text(tr("Search font families…")));
            let families = figcraft_engine::fonts::catalog(&w.query);
            if !figcraft_engine::fonts::downloads_allowed()
                && ui.button(tr("Allow font downloads")).clicked()
                && let Err(e) = figcraft_engine::fonts::allow_downloads()
            {
                w.error = Some(e);
            }
            egui::ScrollArea::vertical().id_salt("cami_google_fonts").max_height(190.).show(ui, |ui| {
                for family in families.iter().filter(|f| figcraft_engine::fonts::source(f).is_some_and(|s| s.contains("Google"))).take(100) {
                    ui.horizontal(|ui| {
                        ui.label(family);
                        if figcraft_text::has_family(family) {
                            if ui.add_enabled(!app.session.selection().is_empty(), egui::Button::new(tr("Apply font"))).clicked() {
                                let ids = app.session.selection().to_vec();
                                app.ui.right_tab = crate::RightTab::Design;
                                app.set_props(&ids, json!({"fontFamily":family}));
                            }
                        } else if ui.button(tr("Download font")).clicked() {
                            w.result(app.session.execute("font.download", &json!({"family":family})));
                        }
                    });
                }
            });
            for (family, status) in figcraft_engine::fonts::downloads() {
                ui.label(format!("{family}: {status:?}"));
            }
            if let Some(e) = &w.error {
                let label = ui.label(e);
                crate::a11y::status(&label, tr("Project status"), e);
            }
        },
    );
    w.resources = open;
}

fn image(w: &mut Workspace, app: &mut FigApp, ctx: &Context) {
    let mut open = true;
    let mut sent = false;
    egui::Window::new(tr("Generate image with AI")).id(egui::Id::unique("cami_generate_image")).open(&mut open).show(ctx,|ui|{
        ui.label(tr("Describe the image. The connected agent needs an image generation tool; a text-only model cannot create image files."));
        ui.add(TextEdit::multiline(&mut w.image_prompt).desired_rows(5).hint_text(tr("Describe the image to generate…")));
        if ui.add_enabled(!w.image_prompt.trim().is_empty(),egui::Button::new(tr("Send image request to agent"))).clicked(){
            let prompt=format!("Generate an original image using an actual available image-generation tool, then place the resulting image in the selected Cami frame using image import commands, preserving existing elements. If no image-generation tool is available, explicitly explain how to connect one; never claim to have generated an image or substitute a fake placeholder. Request: {}",w.image_prompt);
            app.ui.right_tab=crate::RightTab::Design;crate::chat::ask(app,Some(&prompt));sent=true;
        }
    });
    w.image = open && !sent;
}

pub fn quick(app: &mut FigApp, id: &str) {
    if app.session.selection().is_empty() {
        app.toast(tr("Select layers before using this AI action."));
        return;
    }

    let prompt = match id {
        "ai.renameLayers" => {
            "Rename the selected layers and their children with short, meaningful names based on their visual role. Keep hierarchy, order, component bindings and geometry unchanged."
        }
        "ai.organizeLayers" => {
            "Organize the selected layers into a clear hierarchy. Inspect their immediate containers first. Preserve the visible design, grid order, constraints, component inheritance and prototype interactions. Do not reparent across an enclosing component or grid."
        }
        "ai.dummyData" => {
            "Fill the selected text layers with realistic fictional sample data consistent with their labels and available space. Use example.com for fictional email addresses. Preserve component overrides, fonts, layout and existing interactions."
        }
        _ => return,
    };
    app.ui.right_tab = crate::RightTab::Design;
    crate::chat::ask(app, Some(prompt));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers_drag_tests::Ui;
    use crate::live_tests::{flat, text_center};
    use std::sync::{Arc, Mutex, PoisonError};
    struct Picker {
        chosen: Option<PathBuf>,
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl crate::Services for Picker {
        fn pick_folder(&mut self, title: &str) -> crate::DialogFuture {
            self.seen.lock().unwrap_or_else(PoisonError::into_inner).push(title.into());
            Box::pin(std::future::ready(self.chosen.clone()))
        }
    }
    fn root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("cami-workspace-ui-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::canonicalize(root).unwrap()
    }
    #[test]
    fn site_toolbar_opens_chat_and_docks_code() {
        let mut u = Ui::new(figcraft_engine::Session::new());
        u.app.session.execute("frame.create", &json!({"name":"Home","width":360,"height":480})).unwrap();
        for name in ["Create site", "Code"] {
            for _ in 0..3 {
                u.frame(vec![]);
            }
            let out = u.frame_output(vec![]);
            let at = text_center(&flat(&out.shapes), name);
            u.button(at, true);
            u.button(at, false);
        }
        u.frame(vec![]);
        assert!(matches!(u.app.ui.left_tab, crate::LeftTab::Agent));
        assert!(active(&u.app) && u.app.ui.code_project.code);
        assert!(site_context(&u.app).unwrap().contains("No project"));
    }
    #[test]
    fn create_project_click_asks_for_a_location_and_honours_cancellation() {
        let parent = root("picker");
        let mut u = Ui::new(figcraft_engine::Session::new());
        u.app.session.execute("frame.create", &json!({"name":"Screen","width":400,"height":300})).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        u.app.services = Box::new(Picker { chosen: None, seen: seen.clone() });
        u.app.ui.code_project.open = true;
        for _ in 0..3 {
            u.frame(vec![]);
        }
        let out = u.frame_output(vec![]);
        let at = text_center(&flat(&out.shapes), "Create project…");
        u.button(at, true);
        u.button(at, false);
        for _ in 0..3 {
            u.frame(vec![]);
        }
        assert!(!seen.lock().unwrap().is_empty());
        assert!(u.app.session.prefs.code_project.is_none());
        assert!(!parent.join("cami-web").exists());
        u.app.services = Box::new(Picker { chosen: Some(parent.clone()), seen });
        let out = u.frame_output(vec![]);
        let at = text_center(&flat(&out.shapes), "Create project…");
        u.button(at, true);
        u.button(at, false);
        for _ in 0..4 {
            u.frame(vec![]);
        }
        assert!(parent.join("cami-web/src/App.tsx").is_file());
        assert_eq!(u.app.session.prefs.code_project.as_deref(), parent.join("cami-web").to_str());
        let _ = std::fs::remove_dir_all(parent);
    }
    #[test]
    fn editor_keeps_unsaved_text_and_refuses_to_replace_external_changes() {
        let parent = root("conflict");
        let mut app = FigApp::new(figcraft_engine::Session::new(), Box::new(crate::NoServices));
        app.session.execute("frame.create", &json!({"width":100,"height":100})).unwrap();
        let created = app.session.execute("project.create", &json!({"parent":parent,"name":"App"})).unwrap();
        let path = created["path"].as_str().unwrap();
        let mut w = Workspace::default();
        w.load(&mut app, path, "src/App.tsx");
        let first = w.text.clone();
        w.text.push_str("\n// changed in editor\n");
        w.path = Some(path.to_string());
        assert_eq!(w.sync_project("/another/project"), path);
        assert!(w.dirty(), "changing the selected project cannot retarget or discard the buffer");
        let mut ui_app = FigApp::new(figcraft_engine::Session::new(), Box::new(crate::NoServices));
        ui_app.ui.code_project.text = "unsaved".into();
        let ctx = crate::framework::headless_context();
        assert!(hold_close(&mut ui_app, &ctx));
        assert!(ui_app.ui.code_project.open);
        w.load(&mut app, path, "README.md");
        assert_eq!(w.file.as_deref(), Some("src/App.tsx"));
        assert!(w.dirty());
        std::fs::write(Path::new(path).join("src/App.tsx"), "// external change").unwrap();
        w.save(&mut app, path);
        assert!(w.error.is_some());
        assert!(w.dirty());
        assert_eq!(std::fs::read_to_string(Path::new(path).join("src/App.tsx")).unwrap(), "// external change");
        w.text = first;
        w.load(&mut app, path, "src/App.tsx");
        assert_eq!(w.text, "// external change");
        let _ = std::fs::remove_dir_all(parent);
    }
}

fn active(app: &FigApp) -> bool {
    app.session.ds().is_ok_and(|d| app.ui.code_project.owner == Some(d.uid))
}
pub(crate) fn site_context(app: &FigApp) -> Option<String> {
    if !active(app) {
        return None;
    }
    let w = &app.ui.code_project;
    let mut context = String::from(
        "\nBuild a working site together on the current Cami canvas. Use real design commands to create or move editable layers and respect selection, layout, component overrides and prototype interactions. Never publish, connect to servers or request secrets.",
    );
    if let Some(path) = &w.linked {
        context.push_str(&format!(" Linked React/TypeScript project: {path:?}. Current file: {:?}. Use project.files/read/flows. For design edits offer project.sync after approval; for implementation use project.write with expected prior text. Keep data-cami-id and navigation. Never overwrite another contributor's edits.",w.file));
        if w.dirty() {
            context.push_str(" Unsaved editor changes: do not write or sync any files.");
        }
    } else {
        context.push_str(" No project selected. Work on the canvas only until the user chooses Create project.");
    }
    Some(context)
}
pub fn site_bar(app: &mut FigApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let on = active(app);
    egui::Panel::top("site_bar").resizable(false).frame(egui::Frame::NONE.fill(t.panel).inner_margin(6.)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if !on {
                if ui.button(egui::RichText::new(tr("Create site")).color(t.accent_text).strong()).clicked() {
                    let uid = app.session.ds().ok().map(|d| d.uid);
                    let w = &mut app.ui.code_project;
                    if w.dirty() || w.job.is_some() || w.output.is_some() {
                        w.open = true;
                        w.error = Some(tr("Finish the current operation and save your code first.").into());
                        return;
                    }
                    w.owner = uid;
                    w.publishing.reset_destination();
                    w.code = false;
                    w.open = false;
                    w.built = None;
                    w.linked = None;
                    w.status.clear();
                    w.error = None;
                    w.preview = None;
                    w.publishing.open = false;
                    app.ui.right_tab = crate::RightTab::Design;
                    crate::chat::ask(app, None);
                }
                return;
            }
            if ui.button(tr("Design")).clicked() {
                app.ui.code_project.code = false;
                app.ui.right_tab = crate::RightTab::Design;
            }
            if ui.button(tr("Site chat")).clicked() {
                crate::chat::ask(app, None);
            }
            if ui.selectable_label(app.ui.code_project.code, tr("Code")).clicked() {
                app.ui.code_project.code = !app.ui.code_project.code;
            }
            let share = ui.button(format!("{} · {}", tr("Collaborate"), app.session.live().peers.len() + 1));
            crate::live::share_popover(app, &share);
            ui.separator();
            let mut w = std::mem::take(&mut app.ui.code_project);
            if let Some(path) = w.linked.clone() {
                let free = !w.dirty() && w.job.is_none() && w.output.is_none();
                if ui.add_enabled(free, egui::Button::new(tr("Update from canvas"))).clicked() {
                    match app.session.execute("project.sync", &json!({"path":path})) {
                        Ok(v) => {
                            w.refresh(app, &path);
                            if let Some(file) = w.file.clone() {
                                w.load(app, &path, &file);
                            }
                            w.built = None;
                            w.publishing.open = false;
                            w.status = format!("{} · {}", tr("Updated files"), v["updated"]);
                            w.report = None;
                        }
                        Err(e) => {
                            w.error = Some(e.to_string());
                            w.code = true;
                        }
                    }
                }
                if ui.add_enabled(free, egui::Button::new(tr("Preview locally"))).clicked() {
                    if let Some(p) = &w.preview {
                        app.services.open_url(&p.url);
                    } else if Path::new(&path).join("node_modules/vite/bin/vite.js").is_file() {
                        start(&mut w, &path, ui.ctx(), false);
                    } else {
                        w.code = true;
                        w.error = Some(tr("Install dependencies and preview").into());
                    }
                }
                if ui.add_enabled(free, egui::Button::new(tr("Build project"))).clicked() {
                    build(&mut w, &path, ui.ctx());
                }
                if ui.add_enabled(free, egui::Button::new(egui::RichText::new(tr("Publish site")).color(t.accent_on)).fill(t.accent)).clicked() {
                    if w.built.as_ref() == Some(&path) {
                        w.publishing.open = true;
                    } else {
                        w.status = tr("Build the project before publishing.").into();
                    }
                }
            } else {
                if !w.code && ui.button(tr("Create project…")).clicked() {
                    w.code = true;
                }
                if !w.code && ui.button(tr("Open project…")).clicked() {
                    choose_open(app);
                }
            }
            if ui.button(tr("Exit site mode")).clicked() {
                if w.dirty() {
                    w.code = true;
                    w.error = Some(tr("Finish the current operation and save your code first.").into());
                } else {
                    w.owner = None;
                    w.code = false;
                    w.publishing.open = false;
                    w.preview = None;
                    app.ui.left_tab = crate::LeftTab::File;
                }
            }
            if w.output.is_some() || w.job.is_some() {
                ui.spinner();
            } else if !w.status.is_empty() {
                ui.weak(&w.status);
            }
            if w.error.is_some() && !w.code && ui.button(tr("Project status")).clicked() {
                w.code = true;
            }
            app.ui.code_project = w;
        });
    });
}
pub fn docked(app: &mut FigApp, ui: &mut egui::Ui) -> bool {
    if !active(app) || !app.ui.code_project.code {
        return false;
    }
    let mut w = std::mem::take(&mut app.ui.code_project);
    if w.name.is_empty() {
        w.name = "cami-web".into();
    }
    let ctx = ui.ctx().clone();
    egui::Frame::NONE.fill(crate::theme::Tokens::get(&ctx).panel).inner_margin(14.).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::vertical().id_salt("site_editor").show(ui, |ui| {
            ui.heading(tr("Code workspace"));
            contents(&mut w, app, &ctx, ui);
        });
    });
    app.ui.code_project = w;
    true
}
