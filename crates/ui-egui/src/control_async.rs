//! Off-UI-thread workers for slow control-channel and save operations (`file.save` and `ui.render`).
//!
//! Snapshotting `Arc<Document>` / `PreparedNativeSave` on the UI thread takes microseconds; moving
//! PNG rasterization, base64 encoding, thumbnail rendering, and ZIP compression onto dedicated
//! worker threads keeps the desktop event loop responsive while agents render or save large files.

#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use base64::Engine as _;
use egui::Context;
use figcraft_doc::{ExportFormat, ExportSize, NodeId};
use figcraft_engine::cmd::file::{CompletedNativeSave, PreparedNativeSave, export_bytes, export_ids};
use figcraft_engine::file_access::Roots;
use serde_json::{Value, json};

use crate::FigApp;
use crate::control::{ControlReply, ControlRequest, in_document};

enum DoneSave {
    Control { uid: u64, id: Value, reply: Sender<ControlReply>, result: Result<CompletedNativeSave, String> },
    Ui { uid: u64, result: Result<CompletedNativeSave, String> },
}

/// Completion channel for background saves that need a fast UI-thread commit once their disk write
/// finishes.
pub(crate) struct AsyncControl {
    tx: Sender<DoneSave>,
    rx: Receiver<DoneSave>,
    in_flight: usize,
    saving: Vec<u64>,
    /// The tabs Save was chosen in while a save was being written: each is saved in turn once
    /// that one is committed, whichever tab is in front by then, under the file access roots the
    /// choice was made in (an agent's shortcut keeps its own).
    save_again: Vec<(u64, Option<Arc<Roots>>, Value)>,
}

impl Default for AsyncControl {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self { tx, rx, in_flight: 0, saving: Vec::new(), save_again: Vec::new() }
    }
}

impl AsyncControl {
    pub(crate) fn is_saving(&self, uid: u64) -> bool {
        self.saving.contains(&uid) || self.save_again.iter().any(|(u, _, _)| *u == uid)
    }

    pub(crate) fn has_in_flight(&self) -> bool {
        self.in_flight > 0
    }
}

/// Poll completed background saves on the UI thread, committing their saved state and delivering
/// control replies without blocking.
pub(crate) fn poll(app: &mut FigApp, ctx: &Context) {
    let completed: Vec<DoneSave> = app.async_control.rx.try_iter().collect();
    if completed.is_empty() {
        return;
    }
    completed.into_iter().for_each(|done| finish(app, done));
    ctx.request_repaint();
}

/// Test hook: wait for the saves in flight and commit them, as the frames that follow would.
#[cfg(test)]
pub(crate) fn finish_saves(app: &mut FigApp) {
    while app.async_control.has_in_flight() {
        let done = app.async_control.rx.recv().expect("a save in flight answers");
        finish(app, done);
    }
}

/// Commit one finished save on the UI thread and answer whoever asked for it.
fn finish(app: &mut FigApp, done: DoneSave) {
    app.async_control.in_flight = app.async_control.in_flight.saturating_sub(1);
    let uid = match &done {
        DoneSave::Control { uid, .. } | DoneSave::Ui { uid, .. } => *uid,
    };
    app.async_control.saving.retain(|u| *u != uid);
    match done {
        DoneSave::Control { id, reply, result, .. } => {
            let res = result.map(|saved| {
                let result = saved.commit(&mut app.session);
                app.ui.home_view.folders.invalidate();
                result
            });
            let _ = reply.send(ControlReply { id, result: res });
        }
        DoneSave::Ui { result: Ok(saved), .. } => {
            let r = saved.commit(&mut app.session);
            app.ui.home_view.folders.invalidate();
            crate::dialogs::file_saved(app, &r);
        }
        DoneSave::Ui { result: Err(err), .. } => app.show_error(err),
    }
    while !app.async_control.has_in_flight() && !app.async_control.save_again.is_empty() {
        let (uid, roots, params) = app.async_control.save_again.remove(0);
        let Some(i) = app.session.docs.iter().position(|d| d.uid == uid) else { continue };
        let front = std::mem::replace(&mut app.session.active, i);
        figcraft_engine::file_access::confined(roots.as_ref(), || resume_save(app, params));
        if front < app.session.docs.len() {
            app.session.active = front;
        }
    }
}

fn resume_save(app: &mut FigApp, params: Value) {
    if spawn_ui_save_to(app, params.clone()) {
        return;
    }
    if params.get("path").is_some() {
        if let Some(result) = app.run("file.saveAs", params) {
            crate::dialogs::file_saved(app, &result);
        }
    } else {
        app.save();
    }
}

fn is_save(r: &ControlRequest) -> bool {
    r.method == "engine.execute" && r.params.get("command").and_then(Value::as_str) == Some("file.save")
}

/// One save at a time: a `file.save` request waits while another save is being written, so the
/// two can't race each other to the file.
pub(crate) fn waits_for_save(app: &FigApp, r: &ControlRequest) -> bool {
    app.async_control.has_in_flight() && is_save(r)
}

/// Write `prepared` (a panic is an error, so the save in flight always ends).
fn write(prepared: PreparedNativeSave, roots: Option<&Arc<Roots>>) -> Result<CompletedNativeSave, String> {
    figcraft_engine::file_access::confined(roots, || figcraft_engine::guard::run("file.save", || prepared.write())).map_err(|e| e.to_string())
}

/// Spawn a background native save for the UI Save action (`Cmd/Ctrl+S`). Returns `true` if handled
/// (either spawned or failed with an error toast), or `false` to fall back to synchronous save /
/// Save As dialog.
pub(crate) fn spawn_ui_save(app: &mut FigApp) -> bool {
    spawn_ui_save_to(app, json!({}))
}

pub(crate) fn spawn_ui_save_to(app: &mut FigApp, params: Value) -> bool {
    if app.async_control.has_in_flight() {
        if let Ok(uid) = app.session.ds().map(|d| d.uid) {
            let roots = figcraft_engine::file_access::current();
            let same = |(u, r, p): &(u64, Option<Arc<Roots>>, Value)| {
                *u == uid && r.as_ref().map(Arc::as_ptr) == roots.as_ref().map(Arc::as_ptr) && *p == params
            };
            if !app.async_control.save_again.iter().any(same) {
                app.async_control.save_again.push((uid, roots, params));
            }
        }
        return true;
    }
    // The worker writes under the roots this frame runs in (a shortcut an agent sent keeps its own).
    let roots = figcraft_engine::file_access::current().or_else(|| app.automation_roots.clone());
    let prepared = figcraft_engine::file_access::confined(roots.as_ref(), || PreparedNativeSave::prepare(&mut app.session, &params));
    match prepared {
        Ok(Some(prepared)) => {
            let uid = prepared.uid();
            let tx = app.async_control.tx.clone();
            let repaint = app.ui_context.clone();
            let spawned = std::thread::Builder::new().name("figcraft-save".into()).stack_size(figcraft_render::RENDER_STACK).spawn(move || {
                let _ = tx.send(DoneSave::Ui { uid, result: write(prepared, roots.as_ref()) });
                if let Some(ctx) = repaint {
                    ctx.request_repaint();
                }
            });
            match spawned {
                Ok(_) => {
                    app.async_control.in_flight += 1;
                    app.async_control.saving.push(uid);
                    true
                }
                Err(_) => false,
            }
        }
        Ok(None) => false,
        Err(err) => {
            app.show_error(err.to_string());
            true
        }
    }
}

/// Intercept slow control requests (`ui.render` and native `engine.execute("file.save")`) and run
/// them off the UI thread. Returns `None` when the request was handled or spawned asynchronously,
/// or `Some(r)` to fall through to normal synchronous `control::handle`.
pub(crate) fn try_dispatch(app: &mut FigApp, ctx: &Context, r: ControlRequest) -> Option<ControlRequest> {
    if r.method == "ui.render" {
        dispatch_render(app, ctx, r);
        return None;
    }
    if is_save(&r) {
        return dispatch_save(app, ctx, r);
    }
    Some(r)
}

fn dispatch_render(app: &mut FigApp, ctx: &Context, r: ControlRequest) {
    let scale = r.params.get("scale").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.01, ExportSize::MAX_SCALE);
    let path = r.params.get("path").and_then(Value::as_str).map(str::to_owned);
    // The layers `file.export` picks (the ids given, else the selection, else the page), as the
    // window's own `ui.render` asked it for them.
    let ids: Vec<NodeId> =
        r.params.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(figcraft_engine::params::id_of).collect()).unwrap_or_default();
    let targets = if ids.is_empty() { json!({}) } else { json!({"ids": ids}) };
    let snapshot = in_document(app, &r.params, |s| {
        let ids = export_ids(s, &targets).map_err(|e| e.to_string())?;
        Ok((Arc::clone(&s.ds().map_err(|e| e.to_string())?.doc), ids))
    });

    let (doc, ids) = match snapshot {
        Ok(v) => v,
        Err(err) => {
            let _ = r.reply.send(ControlReply { id: r.id, result: Err(err) });
            return;
        }
    };

    let roots = r.roots.or_else(|| app.automation_roots.clone());
    let id = r.id;
    let reply = r.reply;
    let id_bg = id.clone();
    let reply_bg = reply.clone();
    let repaint = ctx.clone();
    let spawned = std::thread::Builder::new().name("figcraft-mcp-render".into()).stack_size(figcraft_render::RENDER_STACK).spawn(move || {
        let result = figcraft_engine::file_access::confined(roots.as_ref(), || {
            let bytes = export_bytes(&doc, &ids, ExportFormat::Png, scale).map_err(|e| e.to_string())?;
            match path {
                Some(path) => {
                    figcraft_engine::file_access::write(&path, &bytes).map_err(|e| e.to_string())?;
                    Ok(json!({"path": path, "bytes": bytes.len(), "format": "png"}))
                }
                None => Ok(json!({"format": "png", "data": base64::engine::general_purpose::STANDARD.encode(&bytes)})),
            }
        });
        let _ = reply_bg.send(ControlReply { id: id_bg, result });
        repaint.request_repaint();
    });
    if let Err(err) = spawned {
        let _ = reply.send(ControlReply { id, result: Err(format!("couldn't start render worker: {err}")) });
    }
}

fn dispatch_save(app: &mut FigApp, ctx: &Context, r: ControlRequest) -> Option<ControlRequest> {
    let params = r.params.get("params").cloned().unwrap_or_else(|| json!({}));
    let roots = r.roots.clone().or_else(|| app.automation_roots.clone());
    let prepared = figcraft_engine::file_access::confined(roots.as_ref(), || {
        in_document(app, &r.params, |s| PreparedNativeSave::prepare(s, &params).map_err(|e| e.to_string()))
    });
    match prepared {
        Ok(Some(prepared)) => {
            let uid = prepared.uid();
            let tx = app.async_control.tx.clone();
            let id = r.id;
            let reply = r.reply;
            let id_bg = id.clone();
            let reply_bg = reply.clone();
            let repaint = ctx.clone();
            let spawned = std::thread::Builder::new().name("figcraft-mcp-save".into()).stack_size(figcraft_render::RENDER_STACK).spawn(move || {
                let _ = tx.send(DoneSave::Control { uid, id: id_bg, reply: reply_bg, result: write(prepared, roots.as_ref()) });
                repaint.request_repaint();
            });
            match spawned {
                Ok(_) => {
                    app.async_control.in_flight += 1;
                    app.async_control.saving.push(uid);
                    None
                }
                Err(err) => {
                    let _ = reply.send(ControlReply { id, result: Err(format!("couldn't start save worker: {err}")) });
                    None
                }
            }
        }
        Ok(None) => Some(r),
        Err(err) => {
            let _ = r.reply.send(ControlReply { id: r.id, result: Err(err) });
            None
        }
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;
    #[test]
    fn a_failed_worker_stops_progress_and_reports_the_error() {
        let mut app = FigApp::new(figcraft_engine::Session::new(), Box::new(crate::NoServices));
        let uid = app.session.ds().unwrap().uid;
        app.async_control.in_flight = 1;
        app.async_control.saving.push(uid);
        assert!(app.async_control.is_saving(uid));
        app.async_control.tx.send(DoneSave::Ui { uid, result: Err("disk write failed".into()) }).unwrap();
        poll(&mut app, &Context::default());
        assert!(!app.async_control.is_saving(uid));
        assert!(!app.async_control.has_in_flight());
        assert!(app.ui.last_error.is_some());
        assert!(app.session.ds().unwrap().path.is_none(), "a failed save cannot claim a new file location");
    }
    #[test]
    fn an_in_progress_save_has_an_accessible_status_in_its_tab_and_on_home() {
        let mut u = crate::layers_drag_tests::Ui::new(figcraft_engine::Session::new());
        let uid = u.app.session.ds().unwrap().uid;
        u.app.async_control.in_flight = 1;
        u.app.async_control.saving.push(uid);
        u.ctx.enable_accesskit();
        for home in [false, true] {
            u.app.ui.home = home;
            let output = u.frame_output(vec![]);
            let tree = output.platform_output.accesskit_update.unwrap();
            assert!(tree.nodes.iter().any(|(_, n)| n.role() == egui::accesskit::Role::Status && n.label().is_some_and(|s| s.starts_with("Saving "))));
            assert!(u.app.inspect()["savingDocuments"].as_array().unwrap().iter().any(|id| id.as_u64() == Some(uid)));
        }
    }
}
