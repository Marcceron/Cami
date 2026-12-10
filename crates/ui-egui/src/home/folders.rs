//! Home's browser for real folders. Directory reads run off the UI thread.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::{Key, Ui};
use figcraft_engine::cmd::folders::Entry;
use serde_json::json;

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::Tokens;
use crate::{FigApp, a11y};

#[derive(Default)]
pub struct Browser {
    root: Option<PathBuf>,
    path: Option<PathBuf>,
    entries: Vec<Entry>,
    pending: Option<Receiver<Result<Vec<Entry>, String>>>,
    error: Option<String>,
    query: String,
    selected: Option<String>,
    new_folder: Option<String>,
    refresh: bool,
}

impl Browser {
    fn open(&mut self, root: PathBuf, path: PathBuf, ctx: &egui::Context, roots: Option<std::sync::Arc<figcraft_engine::file_access::Roots>>) {
        let (tx, rx) = channel();
        self.pending = None;
        let changed = self.path.as_ref() != Some(&path);
        self.root = Some(root);
        self.path = Some(path.clone());
        self.refresh = false;
        if changed {
            self.entries.clear();
            self.query.clear();
            self.selected = None;
            self.new_folder = None;
        }
        self.error = None;
        let repaint = ctx.clone();
        match std::thread::Builder::new().name("cami-folder-list".into()).spawn(move || {
            let result =
                figcraft_engine::file_access::confined(roots.as_ref(), || figcraft_engine::cmd::folders::list(&path)).map_err(|e| e.to_string());
            let _ = tx.send(result);
            repaint.request_repaint();
        }) {
            Ok(_) => self.pending = Some(rx),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(crate) fn invalidate(&mut self) {
        self.refresh = true;
    }

    pub(crate) fn inspect(&self, prefs: &figcraft_engine::Prefs) -> serde_json::Value {
        json!({"roots": prefs.local_folders, "path": self.path, "loading": self.pending.is_some(), "selected": self.selected, "error": self.error})
    }

    fn poll(&mut self) {
        let result = self.pending.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(value) => Some(value),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(tr("Couldn't read this folder.").into())),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        });
        if let Some(result) = result {
            self.pending = None;
            match result {
                Ok(entries) => self.entries = entries,
                Err(error) => self.error = Some(error),
            }
        }
    }
}

fn navigate(app: &mut FigApp, ctx: &egui::Context, root: PathBuf, path: PathBuf) {
    let roots = figcraft_engine::file_access::current().or_else(|| app.automation_roots.clone());
    app.ui.home_view.folders.open(root, path, ctx, roots);
}

fn remember(app: &mut FigApp, ctx: &egui::Context, path: PathBuf) {
    if let Some(result) = app.run("folder.add", json!({"path": path}))
        && let Some(path) = result["path"].as_str().map(PathBuf::from)
    {
        navigate(app, ctx, path.clone(), path);
    }
}

fn choose(app: &mut FigApp) {
    app.pick_folder(tr("Choose folder"), |app, path| {
        if let Some(ctx) = app.ui_context.clone() {
            remember(app, &ctx, path);
        }
    });
}

pub fn show(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    ui.heading(tr("Folders"));
    ui.add_space(12.0);
    if cfg!(target_arch = "wasm32") {
        ui.label(tr("Local folders are available in the desktop app."));
        return;
    }
    app.ui.home_view.folders.poll();
    let ctx = ui.ctx().clone();
    add_locations(app, ui, &ctx);
    let browser = &app.ui.home_view.folders;
    let (Some(path), Some(root)) = (browser.path.clone(), browser.root.clone()) else {
        show_roots(app, ui, t, &ctx);
        return;
    };
    if app.ui.home_view.folders.refresh {
        navigate(app, &ctx, root.clone(), path.clone());
    }
    controls(app, ui, t, &ctx, &root, &path);
    if app.ui.home_view.folders.path.is_none() {
        return;
    }
    show_entries(app, ui, t, &root);
    create_dialog(app, &ctx, root, path);
}

fn add_locations(app: &mut FigApp, ui: &mut Ui, ctx: &egui::Context) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Add existing folder")).clicked() {
            choose(app);
        }
        if let Some(desktop) = app.services.desktop_folder()
            && ui.button(tr("Use Cami folder on Desktop")).clicked()
        {
            let path = desktop.join("Cami");
            if path.is_dir() {
                remember(app, ctx, path);
            } else if let Some(result) = app.run("folder.create", json!({"parent": desktop, "name": "Cami"}))
                && let Some(path) = result["path"].as_str().map(PathBuf::from)
            {
                remember(app, ctx, path);
            }
        }
    });
    ui.add_space(12.0);
}

fn show_roots(app: &mut FigApp, ui: &mut Ui, t: &Tokens, ctx: &egui::Context) {
    ui.label(tr("Choose a folder or create Cami on your Desktop. Files stay in their real locations."));
    for folder in app.session.prefs.local_folders.clone() {
        let path = PathBuf::from(&folder);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
            icons::paint(ui.painter(), r.shrink(3.0), Icon::Folder, t.icon);
            if ui.button(path.file_name().unwrap_or(path.as_os_str()).to_string_lossy()).clicked() {
                navigate(app, ctx, path.clone(), path.clone());
            }
            if ui.button(tr("Show in folder")).clicked() {
                app.services.reveal_path(&path);
            }
            if ui.button(tr("Remove from Cami")).clicked() {
                app.run("folder.remove", json!({"path": path}));
            }
        });
        ui.label(egui::RichText::new(folder).small().color(t.text_secondary));
        ui.add_space(8.0);
    }
}

fn controls(app: &mut FigApp, ui: &mut Ui, t: &Tokens, ctx: &egui::Context, root: &Path, path: &Path) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("All folders")).clicked() {
            app.ui.home_view.folders = Browser::default();
        }
        if let Some(parent) = path.parent().filter(|p| p.starts_with(root))
            && ui.button(tr("Parent folder")).clicked()
        {
            navigate(app, ctx, root.to_path_buf(), parent.to_path_buf());
        }
        if ui.button(tr("Refresh")).clicked() {
            navigate(app, ctx, root.to_path_buf(), path.to_path_buf());
        }
        if ui.button(tr("Show in folder")).clicked() {
            app.services.reveal_path(path);
        }
        if ui.button(tr("Copy location")).clicked() {
            app.services.clipboard_set_text(&path.to_string_lossy());
        }
    });
    ui.label(egui::RichText::new(path.to_string_lossy()).small().color(t.text_secondary));
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("New folder")).clicked() {
            app.ui.home_view.folders.new_folder = Some(String::new());
        }
        if ui.button(tr("New design file here")).clicked() {
            app.services.set_file_dialog_folder(path);
            app.run("file.new", json!({}));
            app.ui.home = false;
            app.save_as_dialog();
        }
        if !app.session.docs.is_empty() && ui.button(tr("Save current file here")).clicked() {
            app.services.set_file_dialog_folder(path);
            app.save_as_dialog();
        }
    });
    ui.add_space(10.0);
}

fn show_entries(app: &mut FigApp, ui: &mut Ui, t: &Tokens, root: &Path) {
    let ctx = ui.ctx().clone();
    let response = ui.add(egui::TextEdit::singleline(&mut app.ui.home_view.folders.query).hint_text(tr("Search this folder")));
    a11y::text(&response, tr("Search this folder"), &app.ui.home_view.folders.query);
    if app.ui.home_view.folders.pending.is_some() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new());
            ui.label(tr("Reading folder…"));
        });
    }
    if let Some(error) = &app.ui.home_view.folders.error {
        ui.colored_label(t.danger, error);
    }
    let query = app.ui.home_view.folders.query.to_lowercase();
    let entries: Vec<_> = app.ui.home_view.folders.entries.iter().filter(|e| e.name.to_lowercase().contains(&query)).cloned().collect();
    if entries.is_empty() && app.ui.home_view.folders.pending.is_none() && app.ui.home_view.folders.error.is_none() {
        ui.label(tr("No files or folders to show."));
    }
    egui::ScrollArea::vertical().id_salt("local_folder_files").max_height(ui.available_height().max(120.0)).show_rows(
        ui,
        32.0,
        entries.len(),
        |ui, range| {
            for i in range {
                let entry = &entries[i];
                entry_row(app, ui, t, &ctx, root, entry);
            }
        },
    );
}

fn entry_row(app: &mut FigApp, ui: &mut Ui, t: &Tokens, ctx: &egui::Context, root: &Path, entry: &Entry) {
    ui.push_id(&entry.path, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
            icons::paint(ui.painter(), r.shrink(3.0), if entry.directory { Icon::Folder } else { Icon::Page }, t.icon);
            let selected = app.ui.home_view.folders.selected.as_deref() == Some(&entry.path);
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let response = ui.selectable_label(selected, &entry.name);
            let open = response.double_clicked() || ((response.has_focus() || response.lost_focus()) && enter);
            if response.clicked() {
                response.request_focus();
                app.ui.home_view.folders.selected = Some(entry.path.clone());
            }
            let mut open = open;
            response.context_menu(|ui| {
                if ui.button(tr("Open")).clicked() {
                    open = true;
                    ui.close();
                }
                if ui.button(tr("Show in folder")).clicked() {
                    app.services.reveal_path(Path::new(&entry.path));
                    ui.close();
                }
            });
            if open {
                if entry.directory {
                    navigate(app, ctx, root.to_path_buf(), PathBuf::from(&entry.path));
                } else if crate::opens(Path::new(&entry.path)) {
                    if app.run_user("file.open", json!({"path": entry.path})).is_some() {
                        app.ui.home = false;
                    }
                } else {
                    app.services.reveal_path(Path::new(&entry.path));
                }
            }
        });
    });
}

fn create_dialog(app: &mut FigApp, ctx: &egui::Context, root: PathBuf, path: PathBuf) {
    if let Some(mut name) = app.ui.home_view.folders.new_folder.take() {
        let mut open = true;
        let mut create = false;
        let mut cancel = false;
        egui::Window::new(tr("New folder")).id(egui::Id::unique("cami_home_new_folder")).collapsible(false).resizable(false).open(&mut open).show(
            ctx,
            |ui| {
                ui.label(tr("Folder name"));
                let r = ui.text_edit_singleline(&mut name);
                a11y::text(&r, tr("Folder name"), &name);
                if r.gained_focus() || name.is_empty() {
                    r.request_focus();
                }
                create = ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tr("Create folder"))).clicked()
                    || ((r.has_focus() || r.lost_focus()) && !name.trim().is_empty() && ui.input(|i| i.key_pressed(Key::Enter)));
                cancel = ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(Key::Escape));
            },
        );
        if cancel {
            return;
        }
        if create {
            if app.run("folder.create", json!({"parent": path, "name": name})).is_some() {
                app.ui.home_view.folders.query.clear();
                navigate(app, ctx, root, path);
            } else {
                app.ui.home_view.folders.new_folder = Some(name);
            }
        } else if open {
            app.ui.home_view.folders.new_folder = Some(name);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::layers_drag_tests::Ui as TestUi;
    use crate::live_tests::{flat, has_text, text_center};
    use egui::{Event, Modifiers, PointerButton};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Seen {
        desktop: Option<PathBuf>,
        folder: Option<PathBuf>,
        revealed: Vec<PathBuf>,
        saves: Vec<PathBuf>,
    }
    struct Native(Arc<Mutex<Seen>>);
    impl crate::Services for Native {
        fn desktop_folder(&self) -> Option<PathBuf> {
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).desktop.clone()
        }
        fn set_file_dialog_folder(&mut self, folder: &Path) {
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).folder = Some(folder.to_path_buf());
        }
        fn reveal_path(&mut self, path: &Path) {
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).revealed.push(path.to_path_buf());
        }
        fn pick_save(&mut self, _: &str, name: &str, _: &[&str]) -> crate::DialogFuture {
            let mut seen = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(folder) = seen.folder.as_ref() else {
                return Box::pin(std::future::ready(None));
            };
            let path = folder.join(name);
            seen.saves.push(path.clone());
            Box::pin(std::future::ready(Some(path)))
        }
    }
    fn click(u: &mut TestUi, at: egui::Pos2) {
        for pressed in [true, false] {
            u.frame(vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]);
        }
    }
    fn settled(u: &mut TestUi) -> Result<Vec<egui::Shape>, String> {
        for _ in 0..500 {
            let out = u.frame_output(vec![]);
            if u.app.ui.home_view.folders.pending.is_none() {
                return Ok(flat(&out.shapes));
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err("folder listing did not finish".into())
    }
    #[test]
    fn a_real_folder_can_be_created_entered_revealed_and_used_for_save_as() {
        let root = std::env::temp_dir().join(format!("cami-folder-browser-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        std::fs::write(root.join("keep.txt"), b"unchanged").unwrap();
        let mut u = TestUi::new(figcraft_engine::Session::new());
        let seen = Arc::new(Mutex::new(Seen::default()));
        u.app.services = Box::new(Native(seen.clone()));
        u.app.ui.home = true;
        u.app.ui.home_view.section = super::super::Section::Folders;
        remember(&mut u.app, &u.ctx, root.clone());
        let shapes = settled(&mut u).unwrap();
        assert!(has_text(&shapes, root.to_str().unwrap()), "the real folder location is visible");
        click(&mut u, text_center(&shapes, "New folder"));
        u.frame(vec![Event::Text("Proyecto".into())]);
        u.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        u.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
        let shapes = settled(&mut u).unwrap();
        let child = root.join("Proyecto");
        assert!(child.is_dir());
        click(&mut u, text_center(&shapes, "Proyecto"));
        u.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        u.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
        let shapes = settled(&mut u).unwrap();
        assert_eq!(u.app.ui.home_view.folders.path.as_deref(), Some(child.as_path()));
        assert!(has_text(&shapes, child.to_str().unwrap()));
        click(&mut u, text_center(&shapes, "Show in folder"));
        assert_eq!(seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).revealed.last(), Some(&child));
        let shapes = settled(&mut u).unwrap();
        click(&mut u, text_center(&shapes, "New design file here"));
        for _ in 0..4 {
            u.frame(vec![]);
        }
        crate::control_async::finish_saves(&mut u.app);
        let path = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).saves.last().cloned().unwrap();
        assert_eq!(path.parent(), Some(child.as_path()));
        assert!(path.is_file());
        u.app.ui.home = true;
        let shapes = settled(&mut u).unwrap();
        assert!(has_text(&shapes, path.file_name().unwrap().to_str().unwrap()), "saving refreshes the current folder automatically");
        assert_eq!(std::fs::read(root.join("keep.txt")).unwrap(), b"unchanged");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn the_desktop_folder_is_created_only_when_the_person_chooses_it() {
        let desktop = std::env::temp_dir().join(format!("cami-desktop-browser-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&desktop);
        std::fs::create_dir_all(&desktop).unwrap();
        let desktop = std::fs::canonicalize(desktop).unwrap();
        let seen = Arc::new(Mutex::new(Seen { desktop: Some(desktop.clone()), ..Default::default() }));
        let mut u = TestUi::new(figcraft_engine::Session::new());
        u.app.services = Box::new(Native(seen));
        u.app.ui.home = true;
        u.app.ui.home_view.section = super::super::Section::Folders;
        let shapes = flat(&u.frame_output(vec![]).shapes);
        assert!(!desktop.join("Cami").exists());
        click(&mut u, text_center(&shapes, "Use Cami folder on Desktop"));
        let shapes = settled(&mut u).unwrap();
        let path = desktop.join("Cami");
        assert!(path.is_dir());
        assert!(has_text(&shapes, path.to_str().unwrap()));
        assert!(u.app.session.prefs.local_folders.iter().any(|p| Path::new(p) == path));
        std::fs::remove_dir_all(desktop).unwrap();
    }
}
