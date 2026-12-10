//! Cami's MCP client for an authorized desktop window.
//!
//! Consent is read from Cami's own profile. --require-live rechecks that consent
//! before each request and refuses headless fallback after revocation. Window calls
//! authenticate with the link's token and remain confined to the supplied roots.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use craft_control::agents::{self, AgentSettings, Consent, HeadlessFolders, Live, LiveConfig, Route, WhenAppClosed, Window};
use craft_control::auth;
use figcraft_engine::file_access::{Roots, confined};
use figcraft_mcp::{Attached, Backend, Headless};
use serde_json::Value;

/// The app's name in messages and its agent folder's name.
const APP_NAME: &str = "Cami";
/// The settings folder's name in the platform folder, as the app has it (`services::APP_ID`).
const SETTINGS_ID: &str = "Cami";

/// The stable app's settings folder, resolved as the app does (`apps/cami/src/services.rs`):
/// `CAMI_CONFIG_DIR`, a `portable` marker beside the executable, else `Cami` in the
/// platform folder. A Nightly keeps its own profile and never accepts agents.
pub fn settings_dir() -> Option<PathBuf> {
    use craft_settings::{Location, Portable, Rule};
    let probe = craft_settings::Probe { platform_config_dir: platform_dir(), ..Default::default() };
    let resolved = craft_settings::paths::resolve(SETTINGS_ID, &Portable::DEFAULT, &Location::Auto, &probe);
    if resolved.rule == Rule::Fallback {
        return None;
    }
    resolved.dir
}

/// The platform's config folder, read from the environment as the app reads it.
fn platform_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base
}

/// The app's token files, as the app describes them (`apps/cami/src/agents.rs`), for
/// `mcp --attach PORT`.
pub fn control_app() -> auth::App {
    auth::App { name: APP_NAME, data_dir: settings_dir, env, utc, default_port: 7979 }
}

fn env(name: &str) -> Option<OsString> {
    std::env::var_os(format!("CAMI_{name}"))
}

fn utc(secs: u64) -> String {
    format!("{secs} s after 1970")
}

/// The file the app keeps its preferences in, in its settings folder (`apps/cami/src/services.rs`).
const STATE_FILE: &str = "state.json";

/// What the app saved in `dir`, read once: the person's own consent (`prefs.connectAgents`, read
/// with [`figcraft_engine::agents_consent`]: off unless saved as true) and the agent settings
/// (`prefs.agents`, set in Preferences). Off and the defaults when nothing is saved or the file
/// can't be read: the CLI doesn't fail over the app's settings.
pub fn saved(dir: &Path) -> (bool, AgentSettings) {
    let prefs = std::fs::read_to_string(dir.join(STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|mut state| state.get_mut("prefs").map(Value::take))
        .unwrap_or(Value::Null);
    let consent = figcraft_engine::agents_consent(prefs.get("connectAgents").and_then(Value::as_bool));
    let settings = prefs.get("agents").and_then(|a| serde_json::from_value(a.clone()).ok()).unwrap_or_default();
    (consent, settings)
}

/// Only the person's own saved Cami consent authorizes its desktop window.
pub fn allows(consent: bool) -> bool {
    consent
}

/// [`allows`] with the consent saved in the settings folder `dir`.
pub fn allowed(dir: &Path) -> bool {
    allows(saved(dir).0)
}

type WindowRoute = Arc<Mutex<Attached>>;

/// A session without a window and the folders it is confined to.
#[derive(Clone)]
pub struct Session(Arc<Mutex<Headless>>, Arc<Roots>);

/// The folders a session without a window may use: `folders`, with the collaboration servers
/// `servers` allowed. The shared client knows one write folder; when it is the command's first
/// write root, the command's other write roots (`more_write`) count too. The default agent folder
/// is made when it is missing.
fn session(folders: &HeadlessFolders, more_write: &[PathBuf], servers: &[String], default_folder: Option<&Path>) -> Result<Session, String> {
    if let Some(default) = default_folder
        && (folders.write.as_deref() == Some(default) || folders.read.iter().any(|f| f == default))
    {
        std::fs::create_dir_all(default).map_err(|e| format!("can't make the agent folder {}: {e}", default.display()))?;
    }
    let text = |p: &PathBuf| p.display().to_string();
    let read: Vec<String> = folders.read.iter().map(text).collect();
    let commands = folders.write.is_some() && folders.write.as_ref() == more_write.first();
    let write: Vec<String> = if commands { more_write.iter().map(text).collect() } else { folders.write.iter().map(text).collect() };
    let roots = Roots::new(&read, &write)?.with_allowed_servers(servers.to_vec());
    Ok(Session(Arc::new(Mutex::new(Headless::new())), Arc::new(roots)))
}

/// What `cami-cli mcp` was given.
pub struct Options {
    /// Refuse headless fallback and recheck Cami consent before every call.
    pub require_live: bool,
    /// The app's settings folder, where its connection file is.
    pub config_dir: PathBuf,
    /// The automation roots the command was given, checked: every window call carries them, and the
    /// window runs it only while the folders it confines it to lie inside them ([`Attached::within`]).
    pub roots: Roots,
    /// `--automation-read-root`.
    pub read_roots: Vec<PathBuf>,
    /// `--automation-write-root`.
    pub write_roots: Vec<PathBuf>,
    /// `--automation-allow-server`, checked.
    pub servers: Vec<String>,
    /// How long the window may take over each request.
    pub timeout: Option<std::time::Duration>,
    /// Starts the app when a call finds it closed; `None` where this install can't.
    pub launch: Option<agents::LaunchFn>,
    /// `--when-closed`: what a call does while agents may use Cami but it is closed; `None`:
    /// the app's *When Cami is closed* setting.
    pub when_closed: Option<WhenAppClosed>,
    /// What the person allows, given their own consent saved in the app ([`saved`], read before
    /// every call together with the agent settings).
    pub consent: Box<dyn Fn(bool) -> bool + Send + Sync>,
}

/// Whether the window `a` signed in to checks the roots each call carries
/// (`figcraft_engine::file_access::WITHIN_PROBE`); a window from before that gets no call.
fn checks_within(a: &mut Attached) -> Result<(), String> {
    let older = || {
        format!(
            "the open {APP_NAME} window is older than cami-cli and can't keep calls inside the automation roots; update {APP_NAME}, or start `mcp` with --headless"
        )
    };
    match a.call(figcraft_engine::file_access::WITHIN_PROBE, serde_json::json!({})) {
        Ok(answer) if answer["within"] == true => Ok(()),
        Ok(_) => Err(older()),
        // What an app from before the request answers (`control.rs`); anything else is the
        // connection's own failure, said as it is.
        Err(e) if e.starts_with("unknown method") => Err(older()),
        Err(e) => Err(format!("can't reach the {APP_NAME} window: {e}")),
    }
}

/// The MCP backend that routes each call ([`Options`]).
pub struct LiveBackend {
    require_live: bool,
    config_dir: PathBuf,
    live: Live<WindowRoute, Session>,
}

impl LiveBackend {
    pub fn new(o: Options) -> Self {
        let Options { require_live, config_dir, roots, read_roots, write_roots, servers, timeout, launch, when_closed, consent } = o;
        let write_root = write_roots.first().cloned();
        let default_folder = agents::default_folder(APP_NAME);
        let headless_default = default_folder.clone();
        let mut cfg = LiveConfig::new(
            APP_NAME,
            config_dir.clone(),
            move |dir: &Path| {
                let (saved_consent, settings) = saved(dir);
                Consent::new(consent(saved_consent), settings)
            },
            move |w: &Window| {
                let mut a =
                    Attached::signed_in(&w.addr(), w.token.clone()).map_err(|e| format!("can't reach the Cami window at {}: {e}", w.addr()))?;
                checks_within(&mut a)?;
                let a = a.within(&roots);
                let a = match timeout {
                    Some(t) => a.with_timeout(t).map_err(|e| format!("can't reach the Cami window at {}: {e}", w.addr()))?,
                    None => a,
                };
                Ok(Arc::new(Mutex::new(a)))
            },
            move |folders: &HeadlessFolders| session(folders, &write_roots, &servers, headless_default.as_deref()),
        );
        cfg.read_roots = read_roots;
        cfg.write_root = write_root;
        cfg.default_folder = default_folder;
        cfg.launch = launch;
        cfg.when_closed = when_closed;
        Self { require_live, config_dir, live: Live::new(cfg) }
    }

    /// Run `window` or `headless` on the route the next call takes.
    fn route<R>(
        &self,
        window: impl FnOnce(&mut Attached) -> Result<R, String>,
        headless: impl FnOnce(&mut Headless) -> Result<R, String>,
    ) -> Result<R, String> {
        if self.require_live {
            let (consent, settings) = saved(&self.config_dir);
            if !allows(consent) || !settings.allow_agent_control {
                return Err("Cami access is off. Enable Let AI agents use this window in Cami Preferences.".into());
            }
        }
        match self.live.resolve()? {
            Route::Headless(_) if self.require_live => {
                Err("Cami requires an authorized live window; headless fallback is disabled for this connection.".into())
            }
            Route::Window(w) => window(&mut w.lock().unwrap_or_else(PoisonError::into_inner)),
            Route::Headless(Session(h, roots)) => confined(Some(&roots), || headless(&mut h.lock().unwrap_or_else(PoisonError::into_inner))),
        }
    }
}

impl Backend for LiveBackend {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let p = params.clone();
        self.route(|w| w.call(method, params), |h| h.call(method, p))
    }

    fn has_ui(&self) -> bool {
        matches!(self.live.current(), Some(Route::Window(_)))
    }

    fn describe(&self) -> String {
        if self.require_live {
            "the authorized open Cami window; no headless fallback".into()
        } else {
            "the open Cami window while agents may use it, otherwise headless".into()
        }
    }

    fn render_png(&mut self, ids: &[u64], scale: f64) -> Result<Vec<u8>, String> {
        self.route(|w| w.render_png(ids, scale), |h| h.render_png(ids, scale))
    }

    fn screenshot_png(&mut self) -> Result<Vec<u8>, String> {
        self.route(Backend::screenshot_png, Backend::screenshot_png)
    }

    fn window_png(&mut self, window: u64) -> Result<Vec<u8>, String> {
        self.route(|w| w.window_png(window), |h| h.window_png(window))
    }

    fn agent_folders(&mut self) -> Result<Value, String> {
        self.route(Backend::agent_folders, Backend::agent_folders)
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
