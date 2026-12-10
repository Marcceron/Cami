//! Camaleón's independent release notifications. Installation stays with the user: the shared
//! installer requires the original publisher's signing identity, which this fork does not own.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use craft_update::{Http, Release};

use crate::i18n::tr;

const REPO: &str = "Marcceron/figcraft";
const RELEASES: &str = "https://github.com/Marcceron/figcraft/releases";

#[derive(Default)]
enum Status {
    #[default]
    Checking,
    Current,
    Available(Release),
    Failed(String),
}

pub(super) struct Runtime {
    version: String,
    started: bool,
    pending: Option<Receiver<Result<Option<Release>, String>>>,
    status: Status,
    open: bool,
    focus: bool,
}

impl Runtime {
    pub fn new(version: &str) -> Self {
        Self { version: version.to_owned(), started: false, pending: None, status: Status::default(), open: false, focus: false }
    }

    pub fn check(&mut self, ctx: &egui::Context, manual: bool) {
        self.started = true;
        if manual {
            self.open = true;
            self.focus = true;
        }
        if self.pending.is_some() {
            return;
        }
        self.status = Status::Checking;
        let version = self.version.clone();
        let wake = ctx.clone();
        let (tx, rx) = channel();
        match std::thread::Builder::new().name("camaleon-update-check".into()).spawn(move || {
            let result = latest(&version);
            let _ = tx.send(result);
            wake.request_repaint();
        }) {
            Ok(_) => self.pending = Some(rx),
            Err(e) => self.status = Status::Failed(e.to_string()),
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context, startup: bool, requested: bool) {
        if requested || (startup && !self.started) {
            self.check(ctx, requested);
        }
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(tr("Update check failed.").to_owned()),
        };
        self.pending = None;
        self.status = match result {
            Ok(Some(release)) => {
                self.open = true;
                self.focus = true;
                Status::Available(release)
            }
            Ok(None) => Status::Current,
            Err(error) => Status::Failed(error),
        };
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open || ctx.viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        let focus = std::mem::take(&mut self.focus);
        let response = egui::Modal::new(egui::Id::unique("camaleon-updates")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(tr("Camaleón updates"));
            match &self.status {
                Status::Checking => {
                    ui.label(tr("Checking for updates…"));
                }
                Status::Current => {
                    ui.label(tr("Camaleón is up to date."));
                }
                Status::Available(release) => {
                    ui.label(format!("{} → {}", self.version, release.version_label()));
                    ui.label(tr(
                        "Save your work and close Camaleón before replacing the application. Your documents and preferences stay on your Mac.",
                    ));
                    if ui.button(tr("Download update")).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(release.html_url.clone()));
                    }
                }
                Status::Failed(error) => {
                    ui.label(tr("Update check failed."));
                    ui.label(error);
                }
            }
            ui.hyperlink_to(tr("Downloads and updates"), RELEASES);
            let close = ui.button(tr("Close"));
            if focus {
                close.request_focus();
            }
            close.clicked()
        });
        if response.inner || response.should_close() {
            self.open = false;
        }
    }
}

fn latest(version: &str) -> Result<Option<Release>, String> {
    use craft_update::http::Fetched;
    let http = Http::new("FigCraft-Camaleon-update-check")?;
    match http.get_api(&format!("https://api.github.com/repos/{REPO}/releases/latest"), None)? {
        Fetched::Body { text, .. } => offer(&text, version),
        Fetched::NotFound | Fetched::NotModified => Ok(None),
        Fetched::RateLimited { .. } => Err(tr("GitHub's request limit was reached. Try again later.").to_owned()),
    }
}

fn offer(json: &str, version: &str) -> Result<Option<Release>, String> {
    let release = craft_update::parse_github_release(json, REPO)?;
    let running = craft_update::parse_version(version).ok_or("Invalid Camaleón version")?;
    let Some(next) = release.version.as_ref() else { return Ok(None) };
    let asset = format!("figcraft-camaleon-{next}-macos-aarch64.dmg");
    Ok((!release.prerelease && next.pre.is_empty() && next > &running && release.assets.iter().any(|a| a.name == asset)).then_some(release))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn update_notice_takes_keyboard_focus_and_escape_closes_it() {
        let ctx = crate::framework::headless_context();
        ctx.enable_accesskit();
        let mut runtime = Runtime::new("0.23.0");
        runtime.open = true;
        runtime.focus = true;
        runtime.status = Status::Current;
        let input =
            || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
        ctx.run_ui(input(), |_| runtime.show(&ctx)).textures_delta.clear();
        let mut out = ctx.run_ui(input(), |_| runtime.show(&ctx));
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.unwrap();
        let (close, _) = tree.nodes.iter().find(|(_, n)| n.label() == Some("Close")).unwrap();
        assert_eq!(tree.focus, *close, "keyboard focus belongs to the accessible Close button");
        let raw = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..input()
        };
        ctx.run_ui(raw, |_| runtime.show(&ctx)).textures_delta.clear();
        assert!(!runtime.open);
    }

    #[test]
    fn only_a_newer_stable_camaleon_download_is_offered() {
        let fixture = |tag: &str, name: &str| {
            json!({
                "tag_name": tag, "name": tag, "prerelease": false, "draft": false,
                "html_url": format!("https://github.com/{REPO}/releases/tag/{tag}"),
                "assets": [{"name": name, "size": 100, "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{name}")}]
            })
            .to_string()
        };
        let next = fixture("v0.24.0", "figcraft-camaleon-0.24.0-macos-aarch64.dmg");
        assert!(offer(&next, "0.23.0").unwrap().is_some());
        assert!(offer(&next, "0.24.0").unwrap().is_none());
        assert!(offer(&next, "0.25.0").unwrap().is_none());
        assert!(offer(&fixture("v0.24.0", "figcraft-0.24.0-macos-aarch64.dmg"), "0.23.0").unwrap().is_none());
        assert!(offer(&fixture("v0.24.0-rc.1", "figcraft-camaleon-0.24.0-rc.1-macos-aarch64.dmg"), "0.23.0").unwrap().is_none());
        assert!(offer("{}", "0.23.0").is_err());
    }
}
