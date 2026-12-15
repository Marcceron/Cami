//! Native code workspace. The editor is Rust/egui; the user's project runs in their browser.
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
        }
    }
    fn save(&mut self, app: &mut FigApp, path: &str) {
        let Some(file) = &self.file else { return };
        if self.result(app.session.execute("project.write", &json!({"path":path,"file":file,"text":self.text,"expected":self.saved}))).is_some() {
            self.saved = self.text.clone();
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
                    Ok(s) => self.build_output = s,
                    Err(e) => self.error = Some(e),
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
    if w.open {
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
    egui::Window::new(tr("Code workspace")).id(egui::Id::unique("cami_code_workspace")).open(&mut open).default_size(egui::vec2(1100.,720.)).show(ctx,|ui|{
        ui.horizontal_wrapped(|ui|{
            ui.label(tr("Project folder name"));
            ui.add(TextEdit::singleline(&mut w.name).desired_width(140.));
            if ui.button(tr("Create project…")).clicked(){choose_create(app,w);}
            if ui.add_enabled(!w.dirty() && w.job.is_none(),egui::Button::new(tr("Open project…"))).clicked(){choose_open(app);}
            if ui.button(tr("Icons and fonts")).clicked(){w.resources=true;}
        });
        let Some(path)=app.session.prefs.code_project.clone() else{
            ui.label(tr("Create a React and TypeScript project from the current page. You choose where its folder is saved."));return;
        };
        let path=w.sync_project(&path);
        ui.horizontal_wrapped(|ui|{
            ui.label(&path);
            if ui.button(tr("Show in folder")).clicked(){app.services.reveal_path(Path::new(&path));}
            if ui.button(tr("Refresh files")).clicked(){w.refresh(app,&path);}
        });
        ui.horizontal_wrapped(|ui|{
            let busy=w.job.is_some()||w.preview.is_some();
            if ui.add_enabled(!busy,egui::Button::new(tr("Install dependencies and preview"))).clicked(){start(w,&path,ctx,true);}
            if ui.add_enabled(!busy,egui::Button::new(tr("Preview locally"))).clicked(){start(w,&path,ctx,false);}
            if ui.add_enabled(w.preview.is_some(),egui::Button::new(tr("Stop preview"))).clicked(){w.preview=None;}
            if ui.add_enabled(w.output.is_none() && !w.dirty(),egui::Button::new(tr("Build project"))).clicked(){build(w,&path,ctx);}
            if ui.button(tr("Compare design flows")).clicked(){w.report=w.result(app.session.execute("project.flows",&json!({"path":path})));}
            if w.job.is_some()||w.output.is_some(){ui.spinner();ui.label(tr("Working…"));}
        });
        ui.label(tr("Dependencies are downloaded only when you choose Install dependencies and preview. Preview opens in your browser on this computer."));
        if w.files.is_empty(){w.refresh(app,&path);}
        editor(w,app,ui,&path);
        ui.separator();
        ui.label(tr("Ask the agent to improve this project"));
        ui.add(TextEdit::multiline(&mut w.prompt).desired_rows(2).hint_text(tr("Describe the code change…")));
        if ui.add_enabled(!w.prompt.trim().is_empty(),egui::Button::new(tr("Ask AI about project"))).clicked(){
            if w.dirty(){w.error=Some(tr("Save or discard your code changes before asking the agent to edit this file.").into());}
            else{let prompt=format!("Work on the Cami React/TypeScript project at {path:?}. Use project.files, project.read, project.write (with expected original text), and project.flows through run_command. Preserve data-cami-id, component text overrides, and every original interaction in src/cami-flows.json. Inspect pending behaviours and implement them rather than removing warnings. Never overwrite files changed by the user. Report which checks actually ran. Request: {}",w.prompt);crate::chat::ask(app,Some(&prompt));w.open=false;}
        }
        if let Some(report)=&w.report {
            if report["implementationContractChanged"]==true{ui.label(tr("The project's flow contract was edited. Review its interactions before relying on this implementation."));}
            ui.label(if report["designChanged"]==true{tr("Design flows have changed. Ask the agent to update the implementation.")}else{tr("Design flow contract matches the saved source. Browser testing is still required.")});
            for p in report["current"]["pending"].as_array().into_iter().flatten(){ui.label(p["reason"].as_str().unwrap_or_default());}
        }
        if let Some(e)=&w.error {let response=ui.label(e);crate::a11y::status(&response,tr("Project status"),e);}
        if !w.build_output.is_empty(){egui::CollapsingHeader::new(tr("Project output")).show(ui,|ui|{ui.label(&w.build_output);});}
        if let Some(p)=&w.preview {
            ui.label(&p.url);
            if let Ok(bytes)=fa::read_capped(p.path.join(".cami-preview.log"),256*1024){egui::CollapsingHeader::new(tr("Preview output")).show(ui,|ui|{ui.monospace(String::from_utf8_lossy(&bytes));});}
        }
    });
    w.open = open;
}

fn editor(w: &mut Workspace, app: &mut FigApp, ui: &mut egui::Ui, path: &str) {
    ui.columns(2, |cols| {
        cols[0].label(tr("Project files"));
        egui::ScrollArea::vertical().id_salt("cami_project_files").max_height(240.).show(&mut cols[0], |ui| {
            for file in w.files.clone() {
                if ui.selectable_label(w.file.as_deref() == Some(&file), &file).clicked() {
                    w.load(app, path, &file);
                }
            }
        });
        cols[0].add(TextEdit::singleline(&mut w.new_folder).hint_text(tr("New folder relative path…")));
        if cols[0].button(tr("Create project folder")).clicked() {
            w.result(app.session.execute("project.mkdir", &json!({"path":path,"directory":w.new_folder})));
        }
        cols[0].add(TextEdit::singleline(&mut w.new_file).hint_text(tr("New file relative path…")));
        if cols[0].button(tr("Create text file")).clicked()
            && w.result(app.session.execute("project.write", &json!({"path":path,"file":w.new_file,"text":"","expected":null}))).is_some()
        {
            w.refresh(app, path);
        }
        cols[1].label(w.file.as_deref().unwrap_or(tr("Select a project file")));
        if w.file.is_some() {
            let read_only = w.file.as_deref() == Some("cami.project.json") || w.file.as_deref() == Some("package-lock.json");
            egui::ScrollArea::both().id_salt("cami_code_editor_scroll").max_height(300.).show(&mut cols[1], |ui| {
                ui.add(TextEdit::multiline(&mut w.text).code_editor().desired_rows(16).desired_width(f32::INFINITY).interactive(!read_only));
            });
            cols[1].horizontal(|ui| {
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
}

fn choose_create(app: &mut FigApp, w: &mut Workspace) {
    if w.dirty() || w.job.is_some() {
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
                app.ui.code_project.open = true;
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
    let path = PathBuf::from(path);
    let ctx = ctx.clone();
    let (tx, rx) = channel();
    match std::thread::Builder::new().name("cami-project-build".into()).spawn(move || {
        let result = command(&path)
            .args(["run", "build"])
            .output()
            .map_err(|e| e.to_string())
            .map(|o| format!("{}\n{}\n{}", o.status, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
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
