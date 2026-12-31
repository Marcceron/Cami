//! Cami releases, stable by default. Only the bundled verifier may stage or install an update.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use craft_update::{Http, Release};

use crate::i18n::tr;

const REPO: &str = "Marcceron/Cami";
const RELEASES: &str = "https://github.com/Marcceron/Cami/releases";

#[derive(Default)]
enum Status {
    #[default]
    Checking,
    Current,
    Available(Release),
    Ready(String),
    Failed(String),
}

pub(super) struct Runtime {
    version: String,
    next_check: Option<Instant>,
    automatic: bool,
    previews: bool,
    pending: Option<Receiver<Result<Status, String>>>,
    status: Status,
    open: bool,
    focus: bool,
}

impl Runtime {
    pub fn new(version: &str) -> Self {
        Self {
            version: version.to_owned(),
            next_check: None,
            automatic: !disabled_file().is_some_and(|p| p.exists()),
            previews: preview_file().is_some_and(|p| p.is_file()),
            pending: None,
            status: Status::default(),
            open: false,
            focus: false,
        }
    }

    pub fn check(&mut self, ctx: &egui::Context, manual: bool) {
        let delay = Duration::from_secs(6 * 3600);
        self.next_check = Some(Instant::now() + delay);
        ctx.request_repaint_after(delay);
        if manual {
            self.open = true;
            self.focus = true;
        }
        if self.pending.is_some() || matches!(self.status, Status::Ready(_)) {
            return;
        }
        self.status = Status::Checking;
        let version = self.version.clone();
        let wake = ctx.clone();
        let automatic = self.automatic;
        let previews = self.previews;
        let (tx, rx) = channel();
        match std::thread::Builder::new().name("cami-update-check".into()).spawn(move || {
            let result = prepare(&version, automatic, previews);
            let _ = tx.send(result);
            wake.request_repaint();
        }) {
            Ok(_) => self.pending = Some(rx),
            Err(e) => self.status = Status::Failed(e.to_string()),
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context, startup: bool, requested: bool) {
        if startup
            && !matches!(self.status, Status::Ready(_))
            && let Some(at) = self.next_check
        {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
        if requested || (startup && self.next_check.is_none_or(|at| Instant::now() >= at)) {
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
            Ok(Status::Ready(_)) if !self.automatic => {
                self.next_check = None;
                Status::Checking
            }
            Ok(status @ (Status::Available(_) | Status::Ready(_))) => {
                self.open = true;
                self.focus = true;
                status
            }
            Ok(status) => status,
            Err(error) => Status::Failed(error),
        };
    }

    fn restart(&mut self, ctx: &egui::Context) {
        // Discard a result from the previous channel, even if it was ready to install.
        self.pending = None;
        self.status = Status::Checking;
        self.check(ctx, false);
    }

    pub fn install_on_exit(&mut self) {
        if self.automatic
            && let Status::Ready(version) = &self.status
            && let Some(path) = helper()
        {
            let result =
                Command::new(path).arg("install").arg(version).arg(std::process::id().to_string()).stdin(Stdio::null()).stdout(Stdio::null()).spawn();
            if let Err(err) = result {
                eprintln!("Could not start Cami update: {err}");
            } else {
                self.status = Status::Current;
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open || ctx.viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        let focus = std::mem::take(&mut self.focus);
        let response = egui::Modal::new(egui::Id::unique("cami-updates")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(tr("Cami updates"));
            match &self.status {
                Status::Checking => {
                    ui.label(tr("Checking for updates…"));
                }
                Status::Current => {
                    ui.label(tr("Cami is up to date."));
                }
                Status::Available(release) => {
                    ui.label(format!("{} → {}", self.version, release.version_label()));
                    ui.label(tr("Save your work and close Cami before replacing the application. Your documents and preferences stay on your Mac."));
                    if ui.button(tr("Download update")).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(release.html_url.clone()));
                    }
                }
                Status::Ready(next) => {
                    ui.label(format!("{} → {}", self.version, next));
                    ui.label(tr("Update verified. Cami will install it when you quit. Save your work as usual."));
                }
                Status::Failed(error) => {
                    ui.label(tr("Update check failed."));
                    ui.label(error);
                }
            }
            if helper().is_some()
                && let Some(path) = disabled_file()
            {
                let mut auto = self.automatic;
                if ui.checkbox(&mut auto, tr("Install verified updates when I quit Cami")).changed() {
                    let saved = if auto { std::fs::remove_file(path) } else { std::fs::write(path, b"manual") };
                    match saved {
                        Ok(()) => {
                            self.automatic = auto;
                            self.restart(ctx);
                        }
                        Err(e) => self.status = Status::Failed(e.to_string()),
                    }
                }
            }
            if let Some(path) = preview_file() {
                let mut previews = self.previews;
                if ui.checkbox(&mut previews, tr("Include pre-releases")).changed() {
                    let saved = if previews { std::fs::write(path, b"preview") } else { std::fs::remove_file(path) };
                    match saved {
                        Ok(()) => {
                            self.previews = previews;
                            self.restart(ctx);
                        }
                        Err(e) => self.status = Status::Failed(e.to_string()),
                    }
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

fn disabled_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Preferences/dev.marcceron.cami.manual-updates"))
}

fn preview_file() -> Option<PathBuf> {
    Some(disabled_file()?.with_file_name("dev.marcceron.cami.preview-updates"))
}

fn helper() -> Option<PathBuf> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join("cami-update");
    (exe.ends_with("Cami.app/Contents/MacOS/cami") && path.is_file()).then_some(path)
}

fn signed_assets(release: &Release) -> bool {
    let Some(next) = release.version.as_ref() else { return false };
    let zip = format!("cami-{next}-macos-aarch64.zip");
    release.tag == format!("v{next}") && [zip.clone(), format!("{zip}.sig")].iter().all(|name| release.assets.iter().any(|a| a.name == *name))
}

fn prepare(version: &str, automatic: bool, previews: bool) -> Result<Status, String> {
    let Some(release) = latest(version, previews)? else { return Ok(Status::Current) };
    if automatic
        && let Some(path) = helper()
        && let Some(next) = release.version.as_ref()
    {
        if signed_assets(&release) {
            let result = Command::new(path).arg("stage").arg(next.to_string()).output().map_err(|e| e.to_string())?;
            if !result.status.success() {
                return Err(String::from_utf8_lossy(&result.stderr).chars().take(240).collect());
            }
            return Ok(Status::Ready(next.to_string()));
        }
    }
    Ok(Status::Available(release))
}

fn latest(version: &str, previews: bool) -> Result<Option<Release>, String> {
    use craft_update::http::Fetched;
    let http = Http::new("Cami-update-check")?;
    match http.get_api(&format!("https://api.github.com/repos/{REPO}/releases?per_page=30"), None)? {
        Fetched::Body { text, .. } => choose(&text, version, previews),
        Fetched::NotFound => Err("Cami releases could not be reached.".into()),
        Fetched::NotModified => Ok(None),
        Fetched::RateLimited { .. } => Err(tr("GitHub's request limit was reached. Try again later.").to_owned()),
    }
}

fn choose(json: &str, version: &str, previews: bool) -> Result<Option<Release>, String> {
    let items: Vec<serde_json::Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let running = craft_update::parse_version(version).ok_or("Invalid Cami version")?;
    let mut best: Option<Release> = None;
    for item in items {
        if item["draft"] != false || (item["prerelease"] != false && !previews) {
            continue;
        }
        let Ok(release) = craft_update::parse_github_release(&item.to_string(), REPO) else { continue };
        let Some(next) = release.version.as_ref() else { continue };
        // The macOS helper only installs numeric vX.Y.Z tags, including GitHub pre-releases.
        if next <= &running || !next.pre.is_empty() || !next.build.is_empty() || release.tag != format!("v{next}") {
            continue;
        }
        let dmg = format!("cami-{next}-macos-aarch64.dmg");
        if !release.assets.iter().any(|a| a.name == dmg) && !signed_assets(&release) {
            continue;
        }
        if best.as_ref().and_then(|r| r.version.as_ref()).is_none_or(|v| next > v) {
            best = Some(release);
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn offer(json: &str, version: &str) -> Result<Option<Release>, String> {
        choose(&format!("[{json}]"), version, false)
    }

    #[test]
    fn stable_by_default_and_preview_by_choice() {
        let fixture = |v: &str, preview: bool, draft: bool| {
            let assets = ["zip", "zip.sig"].map(|ext| {
                let name = format!("cami-{v}-macos-aarch64.{ext}");
                json!({"name":name, "size":128, "browser_download_url":format!("https://github.com/{REPO}/releases/download/v{v}/{name}")})
            });
            json!({"tag_name":format!("v{v}"), "draft":draft, "prerelease":preview, "assets":assets})
        };
        let feed =
            json!([fixture("0.33.0", false, true), fixture("0.32.0", true, false), fixture("0.31.0", false, false), fixture("0.30.0", false, false)])
                .to_string();
        assert_eq!(choose(&feed, "0.29.0", false).unwrap().unwrap().tag, "v0.31.0");
        assert_eq!(choose(&feed, "0.29.0", true).unwrap().unwrap().tag, "v0.32.0");
        assert!(choose(&feed, "0.31.0", false).unwrap().is_none());
        assert!(choose(&feed, "0.32.0", true).unwrap().is_none());
    }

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
    fn only_matching_signed_archives_enable_automatic_install() {
        let mut assets = Vec::new();
        for suffix in ["dmg", "zip", "zip.sig"] {
            let name = format!("cami-0.30.0-macos-aarch64.{suffix}");
            assets.push(json!({"name":name,"size":100,"browser_download_url":format!("https://github.com/{REPO}/releases/download/v0.30.0/{name}")}));
            let mut release = json!({"tag_name":"v0.30.0", "assets":assets, "prerelease":false, "draft":false});
            let parsed = offer(&release.to_string(), "0.29.1").unwrap().unwrap();
            assert_eq!(signed_assets(&parsed), suffix == "zip.sig");
            release["prerelease"] = json!(true);
            assert!(offer(&release.to_string(), "0.29.1").unwrap().is_none());
        }
    }

    #[test]
    fn only_a_newer_stable_cami_download_is_offered() {
        let fixture = |tag: &str, name: &str| {
            json!({
                "tag_name": tag, "name": tag, "prerelease": false, "draft": false,
                "html_url": format!("https://github.com/{REPO}/releases/tag/{tag}"),
                "assets": [{"name": name, "size": 100, "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{name}")}]
            })
            .to_string()
        };
        let next = fixture("v0.24.0", "cami-0.24.0-macos-aarch64.dmg");
        assert!(offer(&next, "0.23.0").unwrap().is_some());
        assert!(offer(&next, "0.24.0").unwrap().is_none());
        assert!(offer(&next, "0.25.0").unwrap().is_none());
        assert!(offer(&fixture("v0.24.0", "figcraft-0.24.0-macos-aarch64.dmg"), "0.23.0").unwrap().is_none());
        assert!(offer(&fixture("v0.24.0-rc.1", "cami-0.24.0-rc.1-macos-aarch64.dmg"), "0.23.0").unwrap().is_none());
        assert!(choose("{}", "0.23.0", false).is_err());
    }
}
