//! Real local folders, shared by Home and automation. Remembering a folder never moves files.
use std::path::{Component, Path};

use serde::Serialize;
use serde_json::json;

use super::{CommandSpec, ok};
use crate::file_access::{self, Access};
use crate::{Result, bad, spec};

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub directory: bool,
}

pub fn directory(path: &Path) -> Result<std::path::PathBuf> {
    let path = file_access::canonicalize(path)?;
    if !file_access::metadata(&path)?.is_dir() {
        return Err(bad("folder.list", "the location is not a folder"));
    }
    Ok(path)
}

pub fn list(path: &Path) -> Result<Vec<Entry>> {
    let path = directory(path)?;
    let paths = file_access::read_dir(&path)?;
    if paths.len() > 10_000 {
        return Err(bad("folder.list", "this folder contains more than 10000 entries; open a smaller folder"));
    }
    let mut entries = Vec::new();
    for path in paths {
        let Some(name) = path.file_name().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.starts_with('.')) else { continue };
        let Ok(meta) = file_access::metadata(&path) else { continue };
        if meta.is_file() || meta.is_dir() {
            entries.push(Entry { name, path: path.to_string_lossy().into_owned(), directory: meta.is_dir() });
        }
    }
    entries.sort_by(|a, b| b.directory.cmp(&a.directory).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then(a.name.cmp(&b.name)));
    Ok(entries)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!("folder.list", "List local folder", "{path} → {path, entries: [{name, path, directory}]}", false, |_, p| {
            let path = directory(Path::new(&crate::params::req_string("folder.list", p, "path")?))?;
            Ok(json!({"path": path, "entries": list(&path)?}))
        }),
        spec!("folder.add", "Remember local folder", "{path} → {path}: adds an existing folder to Home without moving its files", false, |s, p| {
            let path = directory(Path::new(&crate::params::req_string("folder.add", p, "path")?))?.to_string_lossy().into_owned();
            if !s.prefs.local_folders.contains(&path) {
                s.prefs.local_folders.push(path.clone());
            }
            Ok(json!({"path": path}))
        }),
        spec!(
            "folder.remove",
            "Forget local folder",
            "{path}: removes the shortcut from Home; leaves the folder and its files on disk",
            false,
            |s, p| {
                let path = crate::params::req_string("folder.remove", p, "path")?;
                s.prefs.local_folders.retain(|r| r != &path);
                ok()
            }
        ),
        spec!(
            "folder.create",
            "Create local folder",
            "{parent, name} → {path}: creates one new folder, refusing an existing name",
            false,
            |_, p| {
                let parent = directory(Path::new(&crate::params::req_string("folder.create", p, "parent")?))?;
                let name = crate::params::req_string("folder.create", p, "name")?;
                let mut parts = Path::new(&name).components();
                if name.trim().is_empty()
                    || name.contains(['/', '\\'])
                    || !matches!(parts.next(), Some(Component::Normal(_)))
                    || parts.next().is_some()
                {
                    return Err(bad("folder.create", "use a folder name without path separators, . or .."));
                }
                let path = file_access::allow(parent.join(name), Access::Write)?;
                file_access::create_dir(&path)?;
                Ok(json!({"path": path}))
            }
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use std::sync::Arc;

    fn temp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("cami-folders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::canonicalize(p).unwrap()
    }

    #[test]
    fn real_subfolders_and_locations_survive_preference_round_trips_without_moving_files() {
        let root = temp("roundtrip");
        let mut s = Session::empty();
        let created = s.execute("folder.create", &json!({"parent": root, "name": "Diseño"})).unwrap();
        let path = Path::new(created["path"].as_str().unwrap());
        std::fs::write(path.join("document.figcraft"), b"keep").unwrap();
        s.execute("folder.add", &json!({"path": path})).unwrap();
        let saved: crate::Prefs = serde_json::from_value(serde_json::to_value(&s.prefs).unwrap()).unwrap();
        assert!(saved.local_folders.iter().any(|p| Path::new(p) == path));
        let entries = list(&root).unwrap();
        assert!(entries.iter().any(|e| e.directory && e.name == "Diseño" && Path::new(&e.path) == path));
        assert!(s.execute("folder.create", &json!({"parent": root, "name": "Diseño"})).is_err(), "existing folders are never replaced");
        s.execute("folder.remove", &json!({"path": path})).unwrap();
        assert!(s.prefs.local_folders.is_empty());
        assert_eq!(std::fs::read(path.join("document.figcraft")).unwrap(), b"keep");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn creation_refuses_path_traversal_and_automation_keeps_its_roots() {
        let root = temp("confined");
        let inside = root.join("allowed");
        std::fs::create_dir(&inside).unwrap();
        let mut s = Session::new();
        for name in ["..", ".", "../escaped", "a/b", "a\\b", " "] {
            assert!(s.execute("folder.create", &json!({"parent": inside, "name": name})).is_err());
        }
        let p = inside.to_string_lossy().into_owned();
        let roots = Arc::new(file_access::Roots::new(std::slice::from_ref(&p), std::slice::from_ref(&p)).unwrap());
        file_access::confined(Some(&roots), || {
            assert!(s.execute("folder.list", &json!({"path": root})).is_err());
            assert!(s.execute("folder.create", &json!({"parent": root, "name": "outside"})).is_err());
            assert!(s.execute("folder.create", &json!({"parent": inside, "name": "inside"})).is_ok());
        });
        assert!(!root.join("outside").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
