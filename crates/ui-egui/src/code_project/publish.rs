//! Local-only distribution. SFTP never receives the source tree or secrets from chat.
use super::{Command, Context, Duration, Path, PathBuf, Receiver, Stdio, channel, tr};
use std::{fs, io::Write};

#[derive(Default)]
pub(super) struct Publish {
    pub open: bool,
    host: String,
    user: String,
    port: String,
    directory: String,
    review: Option<Snapshot>,
    job: Option<Receiver<Result<String, String>>>,
    message: String,
}
struct Snapshot {
    dir: PathBuf,
    files: Vec<String>,
    bytes: u64,
    project: String,
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn plain(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric) && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}
fn valid(host: &str, user: &str, port: &str, dir: &str) -> bool {
    plain(host) && plain(user) && port.parse::<u16>().is_ok_and(|n| n > 0) && dir.strip_prefix('/').is_some_and(|s| s.split('/').all(plain))
}
impl Snapshot {
    fn new(project: &str) -> Result<Self, String> {
        let root = Path::new(project).join("dist");
        let dir = std::env::temp_dir().join(format!(
            "cami-site-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir).map_err(|e| e.to_string())?;
        let mut out = Self { dir, files: vec![], bytes: 0, project: project.into() };
        out.collect(&root, Path::new(""), 0)?;
        if !out.files.iter().any(|n| n == "index.html") {
            return Err("Missing dist/index.html".into());
        }

        Ok(out)
    }
    fn collect(&mut self, base: &Path, rel: &Path, depth: usize) -> Result<(), String> {
        let from = base.join(rel);
        let meta = fs::symlink_metadata(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        if depth > 20 || meta.is_symlink() || self.files.len() >= 5000 {
            return Err(format!("Unsupported path or site size: {}", rel.display()));
        }
        if meta.is_dir() {
            for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
                let name = entry.map_err(|e| e.to_string())?.file_name();
                if !plain(&name.to_string_lossy()) {
                    return Err(format!("Unsupported filename: {name:?}"));
                }
                self.collect(base, &rel.join(name), depth + 1)?;
            }
            return Ok(());
        }
        let name = rel.to_string_lossy().replace('\\', "/");
        let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !meta.is_file()
            || !"html css js mjs svg webp png jpg jpeg avif gif ico woff woff2 ttf json webmanifest mp4 webm txt xml pdf wasm"
                .split_whitespace()
                .any(|e| e == ext)
        {
            return Err(format!("Not a public asset: {name}"));
        }
        self.bytes += meta.len();
        if self.bytes > 512 * 1024 * 1024 {
            return Err("Site exceeds 512 MiB".into());
        }
        fs::copy(from, self.dir.join(self.files.len().to_string())).map_err(|e| e.to_string())?;
        self.files.push(name);
        Ok(())
    }
    fn batch(&self, dir: &str) -> String {
        let mut commands = format!("cd {dir}\n");
        let mut dirs = std::collections::BTreeSet::new();
        let mut entries: Vec<_> = self.files.iter().enumerate().collect();
        entries.sort_by_key(|(_, n)| n.as_str() == "index.html");
        for (i, name) in entries {
            for (end, _) in name.match_indices('/') {
                if dirs.insert(&name[..end]) {
                    commands.push_str(&format!("-mkdir {}\n", &name[..end]));
                }
            }
            commands.push_str(&format!("put {i} {name}\n"));
        }
        commands
    }
    fn send(self, host: &str, user: &str, port: &str, dir: &str) -> Result<String, String> {
        if !valid(host, user, port, dir) {
            return Err("Invalid SFTP destination".into());
        }
        let mut child = Command::new(if cfg!(unix) { "/usr/bin/sftp" } else { "sftp.exe" })
            .current_dir(&self.dir)
            .args([
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oConnectTimeout=15",
                "-oServerAliveInterval=15",
                "-oServerAliveCountMax=3",
                "-P",
                port,
                "-b",
                "-",
                &format!("{user}@{host}"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut input = child.stdin.take().ok_or("SFTP input unavailable")?;
        let batch = self.batch(dir);
        let writer = std::thread::spawn(move || input.write_all(batch.as_bytes()));
        let result = child.wait_with_output().map_err(|e| e.to_string())?;
        let written = writer.join().map_err(|_| "SFTP input failed")?;
        if !result.status.success() {
            return Err(format!("SFTP {}: {}", result.status, String::from_utf8_lossy(&result.stderr)));
        }
        written.map_err(|e| e.to_string())?;
        Ok(format!("{}: {} → {host}{dir}", tr("Upload complete"), self.files.len()))
    }
}
impl Publish {
    pub fn reset_destination(&mut self) {
        self.review = None;
        self.host.clear();
        self.user.clear();
        self.directory.clear();
        self.port = "22".into();
        self.message.clear();
    }

    pub fn show(&mut self, ctx: &Context, project: &str, busy: bool) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(result) => {
                    self.message = result.unwrap_or_else(|e| e);
                    self.job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.message = "SFTP interrupted".into();
                }
                _ => ctx.request_repaint_after(Duration::from_millis(300)),
            }
        }
        if !self.open {
            return;
        }
        if self.review.as_ref().is_some_and(|s| s.project != project) {
            self.review = None;
        }
        let mut open = true;
        egui::Window::new(tr("Publish site")).open(&mut open).default_width(440.).show(ctx, |ui| {
            ui.label(project);
            ui.label(tr("SFTP · Use an existing SSH key and a verified host. Build the site before reviewing dist."));
            if self.job.is_some() {
                ui.spinner();
            } else if let Some(snapshot) = &self.review {
                ui.strong(format!("{}@{}:{} → {}", self.user, self.host, self.port, self.directory));
                ui.label(format!("{} · {} bytes", snapshot.files.len(), snapshot.bytes));
                egui::ScrollArea::vertical().max_height(165.).show(ui, |ui| {
                    for file in &snapshot.files {
                        ui.monospace(file);
                    }
                });
                ui.label(tr("Matching remote files will be replaced. Other files remain. An interrupted upload may leave a partial site."));
                if ui.button(tr("Change destination")).clicked() {
                    self.review = None;
                } else if ui.add_enabled(!busy, egui::Button::new(tr("Upload reviewed files"))).clicked() {
                    self.upload(ctx);
                }
            } else {
                for (label, value) in [
                    (tr("SFTP host"), &mut self.host),
                    (tr("SSH user"), &mut self.user),
                    (tr("SSH port"), &mut self.port),
                    (tr("Existing remote folder"), &mut self.directory),
                ] {
                    let l = ui.label(label);
                    ui.text_edit_singleline(value).labelled_by(l.id);
                }
                if ui.add_enabled(!busy && !project.is_empty(), egui::Button::new(tr("Review dist files"))).clicked() {
                    self.message.clear();
                    if valid(&self.host, &self.user, &self.port, &self.directory) {
                        match Snapshot::new(project) {
                            Ok(s) => self.review = Some(s),
                            Err(e) => self.message = e,
                        }
                    } else {
                        self.message = tr("Enter host, user, port and an absolute folder such as /public_html.").into();
                    }
                }
            }
            if !self.message.is_empty() {
                let r = ui.label(&self.message);
                crate::a11y::status(&r, tr("Project status"), &self.message);
            }
        });
        self.open = open;
        if !open {
            self.review = None;
        }
    }
    fn upload(&mut self, ctx: &Context) {
        let Some(snapshot) = self.review.take() else { return };
        let (host, user, port, dir) = (self.host.clone(), self.user.clone(), self.port.clone(), self.directory.clone());
        let (tx, rx) = channel();
        self.job = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(snapshot.send(&host, &user, &port, &dir));
            ctx.request_repaint();
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_ambiguous_destinations() {
        assert!(valid("site.example", "web", "2222", "/public_html"));
        for bad in ["/", "/../private", "/web\nput a b", "/a b", "/site/*"] {
            assert!(!valid("host", "user", "22", bad));
        }
        assert!(!valid("-oProxyCommand", "web", "22", "/site"));
    }
    #[test]
    fn snapshot_keeps_reviewed_content_and_uploads_index_last() {
        let project = std::env::temp_dir().join(format!("site-test-{}", std::process::id()));
        fs::create_dir(&project).unwrap();
        let dist = project.join("dist");
        fs::create_dir_all(dist.join("assets")).unwrap();
        fs::write(dist.join("index.html"), "v1").unwrap();
        fs::write(dist.join("assets/site.js"), "script").unwrap();
        let s = Snapshot::new(project.to_str().unwrap()).unwrap();
        fs::write(dist.join("index.html"), "v2").unwrap();
        let batch = s.batch("/web");
        let i = batch.lines().last().unwrap().split_whitespace().nth(1).unwrap();
        assert!(batch.trim_end().ends_with(" index.html"));
        assert_eq!(fs::read_to_string(s.dir.join(i)).unwrap(), "v1");
        #[cfg(target_os = "macos")]
        {
            let remote = project.join("remote");
            fs::create_dir(&remote).unwrap();
            let mut proc = Command::new("/usr/bin/sftp")
                .args(["-D", "/usr/libexec/sftp-server", "-b", "-", "localhost"])
                .current_dir(&s.dir)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            proc.stdin.take().unwrap().write_all(s.batch(remote.to_str().unwrap()).as_bytes()).unwrap();
            assert!(proc.wait().unwrap().success());
            assert_eq!(fs::read_to_string(remote.join("index.html")).unwrap(), "v1");
            assert_eq!(fs::read_to_string(remote.join("assets/site.js")).unwrap(), "script");
        }
        fs::write(dist.join(".env"), "excluded").unwrap();
        assert!(Snapshot::new(project.to_str().unwrap()).is_err());
        fs::remove_dir_all(project).unwrap();
    }
}
