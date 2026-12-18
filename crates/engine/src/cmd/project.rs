//! Local React/TypeScript projects. Files stay under an explicitly chosen directory and every
//! automation access uses the ordinary read/write roots. Templates are original Cami code.
//! Build tooling follows https://vite.dev/guide/ and https://react.dev/learn/build-a-react-app-from-scratch.
use std::path::{Component, Path, PathBuf};

use figcraft_doc::{Document, NodeId, NodeKind};
use serde_json::{Value, json};

use super::CommandSpec;
use crate::file_access::{self as fa, Access};
use crate::{Result, Session, bad, spec};

const MARKER: &str = "cami.project.json";
const MAX_TEXT: u64 = 2 * 1024 * 1024;

fn argument(p: &Value, key: &str) -> Result<String> {
    crate::params::req_string("project", p, key)
}

fn root(p: &Value) -> Result<PathBuf> {
    let root = super::folders::directory(Path::new(&argument(p, "path")?))?;
    let marker_path = fa::canonicalize(root.join(MARKER))?;
    if !marker_path.starts_with(&root) {
        return Err(bad("project", "project metadata must be inside its folder"));
    }
    let bytes = fa::read_capped(marker_path, MAX_TEXT)?;
    let marker: Value = serde_json::from_slice(&bytes).map_err(|e| bad("project", e.to_string()))?;
    if marker["format"] != "cami-react-project" || marker["version"] != 1 {
        return Err(bad("project", "not a supported Cami code project"));
    }
    Ok(root)
}

fn relative(root: &Path, name: &str, access: Access) -> Result<PathBuf> {
    let path = Path::new(name);
    if name.is_empty()
        || name.contains('\\')
        || path.components().any(|c| !matches!(c, Component::Normal(_)))
        || path.components().any(|c| matches!(c.as_os_str().to_str(), Some("node_modules" | ".git")))
    {
        return Err(bad("project", "use a relative project file path without parent traversal or private folders"));
    }
    if path.components().any(|c| c.as_os_str().to_str().is_some_and(|n| n.starts_with(".env"))) {
        return Err(bad("project", "environment files may contain credentials and are not exposed to the agent"));
    }
    let asked = fa::allow(root.join(path), access)?;
    let file = if fa::link_metadata(&asked).is_ok() {
        fa::canonicalize(&asked)?
    } else {
        let parent = asked.parent().ok_or_else(|| bad("project", "missing parent folder"))?;
        fa::canonicalize(parent)?.join(asked.file_name().ok_or_else(|| bad("project", "missing file name"))?)
    };
    if !file.starts_with(root) {
        return Err(bad("project", "the file resolves outside this project"));
    }
    Ok(file)
}

fn read(path: &Path) -> Result<String> {
    String::from_utf8(fa::read_capped(path, MAX_TEXT)?).map_err(|_| bad("project", "this file is not UTF-8 text"))
}

fn collect(doc: &Document, id: NodeId, out: &mut Vec<NodeId>, depth: usize) {
    if depth > 128 || out.len() > 64 {
        return;
    }
    let Some(n) = doc.node(id) else { return };
    match n.kind {
        NodeKind::Frame | NodeKind::Component { .. } => out.push(id),
        _ => {
            for c in &n.children {
                collect(doc, *c, out, depth + 1);
            }
        }
    }
}

/// The source contract, retained verbatim for the agent; unsupported behaviours remain visible.
pub fn contract(doc: &Document, page: NodeId) -> Value {
    let mut screens = Vec::new();
    collect(doc, page, &mut screens, 0);
    let included = |id| screens.iter().any(|s| *s == id || doc.is_ancestor(*s, id));
    let mut pending = Vec::new();
    let mut interactions: Vec<_> = doc
        .nodes()
        .filter(|n| included(n.id))
        .flat_map(|n| n.interactions.iter().map(|i| json!({"source": n.id.0.to_string(), "name": n.name, "interaction": i})))
        .collect();
    for item in &mut interactions {
        if let Some(actions) = item["interaction"]["actions"].as_array_mut() {
            for a in actions {
                if let Some(id) = a["dest"].as_u64() {
                    a["dest"] = json!(id.to_string());
                }
            }
        }
    }
    for item in &interactions {
        let i = &item["interaction"];
        let trigger = i["trigger"]["type"].as_str().unwrap_or("onClick");
        if !matches!(
            trigger,
            "onClick" | "onHover" | "mouseEnter" | "mouseLeave" | "mouseDown" | "mouseUp" | "onPress" | "afterDelay" | "keyPress" | "keyRelease"
        ) {
            pending.push(json!({"source":item["source"], "reason":format!("Trigger {trigger} requires implementation")}));
        }
        for a in i["actions"].as_array().into_iter().flatten() {
            let kind = a["type"].as_str().unwrap_or("");
            if !matches!(kind, "navigate" | "back" | "scrollTo" | "openOverlay" | "swapOverlay" | "closeOverlay" | "openUrl") {
                pending.push(json!({"source":item["source"], "reason":format!("Action {kind} requires implementation")}));
            }
            if (kind == "navigate" && a["preserve_scroll"] == true)
                || (kind == "scrollTo" && a["offset"].as_array().is_some_and(|v| v.iter().any(|x| x.as_f64().unwrap_or(0.) != 0.)))
                || (kind == "openOverlay"
                    && (a["offset"].is_array() || a["position"].as_str().is_some_and(|v| v != "center") || !a["background"].is_null()))
            {
                pending.push(json!({"source":item["source"],"reason":"Custom scroll or overlay positioning needs implementation"}));
            }
            if matches!(kind, "navigate" | "openOverlay" | "swapOverlay") && !screens.iter().any(|s| json!(s.0.to_string()) == a["dest"]) {
                pending.push(json!({"source":item["source"], "reason":"Destination is outside this page's exported screens"}));
            }
        }
        if !matches!(i["transition"]["type"].as_str(), Some("instant" | "dissolve")) {
            pending.push(json!({"source":item["source"], "reason":"This motion requires implementation; preview uses a fade"}));
        }
        if !matches!(i["easing"].as_str(), Some("linear" | "easeIn" | "easeOut" | "easeInOut")) {
            pending.push(json!({"source":item["source"],"reason":"Custom easing requires implementation; preview uses ease"}));
        }
        if i["delay_ms"].as_u64().unwrap_or(0) != 0 {
            pending.push(json!({"source":item["source"], "reason":"Held or delayed pointer triggers require implementation"}));
        }
    }
    let starts = match doc.node(page).map(|n| &n.kind) {
        Some(NodeKind::Page { flows, .. }) => flows.iter().map(|f| json!({"id":f.start.0.to_string(),"name":f.name})).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let start = starts.first().map(|s| s["id"].clone()).unwrap_or_else(|| json!(screens.first().map(|s| s.0.to_string()).unwrap_or_default()));
    json!({"start":start,"starts":starts,"screens":screens.iter().filter_map(|id| doc.node(*id).map(|n| json!({"id": id.0.to_string(), "name": n.name, "file":format!("src/screens/Screen{}.tsx",id.0)}))).collect::<Vec<_>>(), "interactions":interactions, "pending":pending})
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let parent = super::folders::directory(Path::new(&argument(p, "parent")?))?;
    let name = argument(p, "name")?;
    if name.trim().is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\'])
        || Path::new(&name).components().any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(bad("project.create", "choose a plain project folder name"));
    }
    let (mut files, flow, assets) = generate(s, true)?;
    let doc = s.doc()?;
    let hashes = generated_hashes(&files);
    let marker = json!({"format":"cami-react-project", "version":1, "styling":"tailwind-v4", "name":name, "designName":doc.name,"generated":hashes,"page":s.page()?.0.to_string(), "flowContract":flow});
    files.push((MARKER.into(), pretty(&marker)?));
    let path = fa::allow(parent.join(&name), Access::Write)?;
    fa::create_dir(&path)?; // refuses any existing project; never overwrites it
    for (name, text) in &files {
        let file = path.join(name);
        if let Some(parent) = file.parent() {
            fa::create_dir_all(parent)?;
        }
        fa::write(file, text.as_bytes())?;
    }
    write_images(&path, &assets)?;
    s.prefs.code_project = Some(path.to_string_lossy().into_owned());
    Ok(json!({"path":path, "files":files.iter().map(|(n,_)|n).collect::<Vec<_>>(),"pending":marker["flowContract"]["pending"]}))
}

type Assets = std::collections::BTreeMap<String, (String, std::sync::Arc<Vec<u8>>)>;
fn write_images(dir: &Path, assets: &Assets) -> Result<()> {
    if assets.is_empty() {
        return Ok(());
    }
    let folder = relative(dir, "src/assets", Access::Write)?;
    if !fa::exists(&folder) {
        fa::create_dir(&folder)?;
    }
    for (name, bytes) in assets.values() {
        let file = relative(dir, name, Access::Write)?;
        if fa::exists(&file) {
            if fa::read_capped(&file, bytes.len() as u64)?.as_slice() != bytes.as_slice() {
                return Err(bad("project", "An image was changed on disk"));
            }
        } else {
            fa::write(file, bytes.as_slice())?;
        }
    }
    Ok(())
}
type Sources = Vec<(String, String)>;
fn generate(s: &Session, utilities: bool) -> Result<(Sources, Value, Assets)> {
    let doc = s.doc()?;
    let flow = contract(doc, s.page()?);
    let screens = flow["screens"].as_array().ok_or_else(|| bad("project.create", "no screens"))?;
    if screens.is_empty() || screens.len() > 64 {
        return Err(bad("project.create", "the current page needs between 1 and 64 top-level frames"));
    }
    // Generate before creating the folder: bad input leaves no partial project.
    let mut files: Sources = vec![
        ("package.json".into(), package()),
        ("vite.config.ts".into(), "import { defineConfig } from 'vite';\nimport tailwind from '@tailwindcss/vite';\n\nexport default defineConfig({ plugins: [tailwind()] });\n".into()),
        ("src/theme.css".into(), r#"/* Keep the design's typography and element defaults. Omit Preflight. */
@layer theme, base, components, utilities;
@import "tailwindcss/theme.css" layer(theme);
@import "tailwindcss/utilities.css" layer(utilities) source(none);
@source "./**/*.{tsx,ts,jsx,js}";
"#.into()),
        ("tsconfig.json".into(), r#"{"compilerOptions":{"target":"ES2022","lib":["ES2022","DOM","DOM.Iterable"],"module":"ESNext","moduleResolution":"bundler","jsx":"react-jsx","strict":true,"noEmit":true,"resolveJsonModule":true,"allowSyntheticDefaultImports":true,"skipLibCheck":true},"include":["src"]}"#.into()),
        ("index.html".into(), "<!doctype html><html><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Cami project</title></head><body><div id=\"root\"></div><script type=\"module\" src=\"/src/main.tsx\"></script></body></html>".into()),
        ("src/main.tsx".into(), "import { createRoot } from 'react-dom/client';\nimport App from './App';\nimport './theme.css';\nimport './style.css';\ncreateRoot(document.getElementById('root')!).render(<App />);\n".into()),
        ("src/vite-env.d.ts".into(), "/// <reference types=\"vite/client\" />\n".into()),
        ("src/App.tsx".into(), include_str!("project_runtime.tsx").into()),
        ("src/cami-flows.json".into(), pretty(&flow)?),
        (".gitignore".into(), "node_modules/\ndist/\n.cami-preview.log\n".into()),
        ("README.md".into(), "# Local Cami project\n\nRun `npm install --ignore-scripts`, then `npm run dev`. Run `npm run build` to type-check and build.\n\nUse static Tailwind CSS v4 classes in src/components and src/screens. Customize tokens in src/theme.css. The generated src/style.css holds exact canvas measurements. Keep custom components separate to avoid sync conflicts.\n\nEvery generated element has a stable data-cami-id. src/cami-flows.json records the original prototype interactions and outstanding behaviours. Preserve these ids when editing. Cami's flow comparison detects design changes; it does not replace browser tests.\n\nNetwork installation requires Node.js 22.12+ or a supported newer release. No packages are installed when the project is created.\n".into()),
    ];
    let mut imports = String::new();
    let mut map = String::new();
    let mut css = "body{margin:0;background:#f5f5f5;font-family:system-ui}*{box-sizing:border-box}.cami-screen{width:fit-content;margin:auto}.cami-overlay{position:fixed;inset:0;display:grid;place-items:center;background:transparent;z-index:10}.cami-pending{position:fixed;bottom:8px;right:8px;max-width:360px;padding:8px;background:#fff;color:#333;border:1px solid #555;font:12px system-ui;z-index:20}\n".to_string();
    let mut assets = Assets::new();
    for screen in screens {
        let id = screen["id"].as_str().and_then(|x| x.parse::<u64>().ok()).map(NodeId).ok_or_else(|| bad("project.create", "invalid screen id"))?;
        let (markup, mut style, keys) = crate::codegen::project_screen(doc, id, utilities);
        for key in keys {
            if !assets.contains_key(&key) {
                let bytes = doc.images.get(&key).and_then(|image| image.bytes()).ok_or_else(|| bad("project", "Image unavailable in design"))?;
                let ext = match image::guess_format(&bytes) {
                    Ok(image::ImageFormat::Png) => "png",
                    Ok(image::ImageFormat::Jpeg) => "jpg",
                    Ok(image::ImageFormat::WebP) => "webp",
                    Ok(image::ImageFormat::Gif) => "gif",
                    Ok(image::ImageFormat::Avif) => "avif",
                    _ => return Err(bad("project", "Unsupported web image. Use PNG, JPEG, WebP, GIF or AVIF.")),
                };
                use sha2::Digest;
                let name = format!("src/assets/{:x}.{ext}", sha2::Sha256::digest(bytes.as_slice()));
                assets.insert(key.clone(), (name, bytes));
            }
            let file = &assets[&key].0[4..];
            style = style.replacen("url(image.png)", &format!("url(./{file})"), 1);
        }
        if style.contains("url(image.png)") {
            return Err(bad("project", "Unresolved image in screen"));
        }
        if markup.len() + style.len() > MAX_TEXT as usize {
            return Err(bad("project.create", "a generated screen is too large"));
        }
        css.push_str(&style);
        files
            .push((format!("src/screens/Screen{}.tsx", id.0), format!("export default function Screen{}() {{ return (<>\n{markup}</>); }}\n", id.0)));
        imports.push_str(&format!("import Screen{} from './screens/Screen{}';\n", id.0, id.0));
        map.push_str(&format!("'{}': Screen{},\n", id.0, id.0));
    }
    files.push(("src/screens.ts".into(), format!("{imports}export const screens = {{ {map} }};\n")));
    files.push(("src/style.css".into(), css));
    Ok((files, flow, assets))
}
fn hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
fn generated_hashes(files: &Sources) -> Value {
    Value::Object(
        files
            .iter()
            .filter(|(name, _)| name.starts_with("src/screens") || matches!(name.as_str(), "src/style.css" | "src/cami-flows.json"))
            .map(|(name, text)| (name.clone(), Value::String(hash(text))))
            .collect(),
    )
}
fn sync(s: &mut Session, p: &Value) -> Result<Value> {
    let dir = root(p)?;
    let marker = relative(&dir, MARKER, Access::Write)?;
    let original = read(&marker)?;
    let mut meta: Value = serde_json::from_str(&original).map_err(|e| bad("project.sync", e.to_string()))?;
    if meta["designName"] != s.doc()?.name
        || meta["page"].as_str().and_then(|n| n.parse::<u64>().ok()) != Some(s.page()?.0)
        || !meta["generated"].is_object()
    {
        return Err(bad("project.sync", "Select the matching design and page. Older projects need a new export in a separate folder."));
    }
    let (files, flow, assets) = generate(s, meta["styling"] == "tailwind-v4")?;
    let hashes = generated_hashes(&files);
    let mut changes = Vec::new();
    let mut conflicts = Vec::new();
    for (name, text) in &files {
        if hashes[name].is_null() {
            continue;
        }
        let path = relative(&dir, name, Access::Write)?;
        let old = if fa::exists(&path) { Value::String(hash(&read(&path)?)) } else { Value::Null };
        if old == hashes[name] || (!old.is_null() && hashes[name] == meta["generated"][name]) {
            continue;
        }
        if old != meta["generated"][name] {
            conflicts.push(name);
            continue;
        }
        changes.push((name, text, path, old));
    }
    if !conflicts.is_empty() {
        return Err(bad("project.sync", format!("Edited or missing files. Merge manually: {conflicts:?}")));
    }
    write_images(&dir, &assets)?;
    for (name, text, path, old) in &changes {
        let current = if fa::exists(path) { Value::String(hash(&read(path)?)) } else { Value::Null };
        if current != *old {
            return Err(bad("project.sync", format!("Changed during sync: {name}")));
        }
        fa::write(path, text.as_bytes())?;
    }
    if read(&marker)? != original {
        return Err(bad("project.sync", "Project changed during sync"));
    }
    meta["generated"] = hashes;
    meta["flowContract"] = flow;
    fa::write(marker, pretty(&meta)?.as_bytes())?;
    Ok(json!({"updated":changes.len(),"pending":meta["flowContract"]["pending"]}))
}
fn pretty(v: &Value) -> Result<String> {
    serde_json::to_string_pretty(v).map_err(|e| bad("project", e.to_string()))
}

fn package() -> String {
    // Exact versions are intentionally kept stable per generated project; npm creates its lockfile.
    json!({"name":"cami-local-project", "version":"0.1.0", "private":true, "type":"module",
        "scripts":{"dev":"vite --host 127.0.0.1", "build":"tsc --noEmit && vite build"},
        "dependencies":{"react":"19.3.1","react-dom":"19.3.1"},
        "devDependencies":{"tailwindcss":"4.3.5","@tailwindcss/vite":"4.3.5","typescript":"7.0.2","vite":"8.4.4","@types/react":"19.3.4","@types/react-dom":"19.3.0"}})
    .to_string()
}

fn files(root: &Path, dir: &Path, out: &mut Vec<String>, folders: &mut Vec<String>, depth: usize) -> Result<()> {
    if depth > 16 || out.len() + folders.len() > 2000 {
        return Err(bad("project.files", "project is too large to list"));
    }
    for p in fa::read_dir(dir)? {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        if name.starts_with('.') || matches!(name, "node_modules" | "dist" | "target") {
            continue;
        }
        if fa::link_metadata(&p)?.file_type().is_symlink() {
            continue;
        }
        if fa::is_dir(&p) {
            if let Ok(d) = p.strip_prefix(root) {
                folders.push(d.to_string_lossy().into_owned());
            }
            files(root, &p, out, folders, depth + 1)?;
        } else if let Ok(n) = p.strip_prefix(root) {
            out.push(n.to_string_lossy().into_owned());
        }
    }
    Ok(())
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "project.create",
            "Create code project",
            "{parent, name}: create a new React/TypeScript project from the current page in a NEW folder; never overwrites",
            false,
            create
        ),
        spec!(
            "project.sync",
            "Update site from canvas",
            "{path}: update generated screens, styles and flows only when no manual edits conflict",
            false,
            sync
        ),
        spec!("project.files", "List code project files", "{path}: existing Cami project → {files}", false, |_, p| {
            let root = root(p)?;
            let mut out = Vec::new();
            let mut folders = Vec::new();
            files(&root, &root, &mut out, &mut folders, 0)?;
            folders.sort();
            out.sort();
            Ok(json!({"path":root,"files":out,"folders":folders}))
        }),
        spec!(
            "project.mkdir",
            "Create code project folder",
            "{path, directory}: creates one new relative folder within the selected project",
            false,
            |_, p| {
                let root = root(p)?;
                let name = argument(p, "directory")?;
                let dir = relative(&root, &name, Access::Write)?;
                fa::create_dir(dir)?;
                Ok(json!({"created":name}))
            }
        ),
        spec!(
            "project.read",
            "Read code project file",
            "{path, file}: UTF-8 text up to 2 MiB → {text}; private folders and traversal refused",
            false,
            |_, p| {
                let root = root(p)?;
                let path = relative(&root, &argument(p, "file")?, Access::Read)?;
                Ok(json!({"text":read(&path)?}))
            }
        ),
        spec!(
            "project.write",
            "Write code project file",
            "{path, file, text, expected}: writes only if disk text still matches expected (null for NEW file); never creates parent folders",
            false,
            |_, p| {
                let root = root(p)?;
                let name = argument(p, "file")?;
                if matches!(name.as_str(), MARKER | "package-lock.json") {
                    return Err(bad("project.write", "project metadata and lockfiles are read-only here"));
                }
                let path = relative(&root, &name, Access::Write)?;
                let text = argument(p, "text")?;
                if text.len() > MAX_TEXT as usize {
                    return Err(bad("project.write", "file is larger than 2 MiB"));
                }
                let previous = if fa::exists(&path) { Some(read(&path)?) } else { None };
                let expected = p.get("expected").ok_or_else(|| bad("project.write", "provide expected text, or null for a new file"))?;
                if previous.as_deref() != expected.as_str() || (!expected.is_null() && !expected.is_string()) {
                    return Err(bad("project.write", "file changed on disk; reload it before saving"));
                }
                fa::write(&path, text.as_bytes())?;
                Ok(json!({"saved":true,"file":name}))
            }
        ),
        spec!(
            "project.flows",
            "Compare project design flows",
            "{path}: compare saved source contract against current design page; pending behaviours are explicit, not reported as implemented",
            false,
            |s, p| {
                let root = root(p)?;
                let marker: Value = serde_json::from_str(&read(&root.join(MARKER))?).map_err(|e| bad("project.flows", e.to_string()))?;
                let now = contract(s.doc()?, s.page()?);
                let implementation: Value = serde_json::from_str(&read(&relative(&root, "src/cami-flows.json", Access::Read)?)?)
                    .map_err(|e| bad("project.flows", e.to_string()))?;
                Ok(
                    json!({"designChanged":marker["flowContract"]!=now,"implementationContractChanged":implementation["interactions"]!=marker["flowContract"]["interactions"],"current":now,"original":marker["flowContract"]}),
                )
            }
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn temp(label: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("cami-project-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::canonicalize(p).unwrap()
    }
    fn id(v: Value) -> NodeId {
        NodeId(v["id"].as_u64().unwrap())
    }
    fn frame(s: &mut Session, name: &str) -> NodeId {
        id(s.execute("frame.create", &json!({"name":name,"width":400,"height":300})).unwrap())
    }
    fn text(s: &mut Session, parent: NodeId, label: &str, y: f64) -> NodeId {
        let id = id(s.execute("text.create", &json!({"text":label,"x":20,"y":y,"props":{"fontSize":24}})).unwrap());
        s.execute("node.reparent", &json!({"ids":[id],"parent":parent})).unwrap();
        id
    }
    fn fixture() -> Session {
        let mut s = Session::new();
        let a = frame(&mut s, "Home");
        let b = frame(&mut s, "Details");
        let modal = frame(&mut s, "Modal");
        let go = text(&mut s, a, "Go to details", 30.);
        let back = text(&mut s, b, "Go back", 30.);
        let open = text(&mut s, b, "Open dialog", 90.);
        let close = text(&mut s, modal, "Close dialog", 30.);
        for (source, action) in [
            (go, json!({"type":"navigate","dest":b})),
            (back, json!({"type":"back"})),
            (open, json!({"type":"openOverlay","dest":modal})),
            (close, json!({"type":"closeOverlay"})),
        ] {
            s.execute("proto.interaction.add", &json!({"id":source,"action":action,"transition":{"type":"dissolve"}})).unwrap();
        }
        s.execute("proto.flow.add", &json!({"start":a,"name":"Main flow"})).unwrap();
        s
    }
    #[test]
    fn legacy_sync_keeps_css_without_tailwind() {
        let mut s = fixture();
        let (files, _, _) = generate(&s, false).unwrap();
        let parent = temp("legacy");
        let created = s.execute("project.create", &json!({"parent":parent,"name":"Legacy"})).unwrap();
        let path = PathBuf::from(created["path"].as_str().unwrap());
        let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(path.join(MARKER)).unwrap()).unwrap();
        meta.as_object_mut().unwrap().remove("styling");
        std::fs::write(path.join(MARKER), meta.to_string()).unwrap();
        s.execute("project.sync", &json!({"path":path})).unwrap();
        for (name, content) in files {
            if name.starts_with("src/screens/") || name == "src/style.css" {
                assert_eq!(std::fs::read_to_string(path.join(name)).unwrap(), content);
            }
        }
    }

    #[test]
    fn site_sync_tracks_visual_changes_and_preserves_manual_edits() {
        let parent = temp("sync");
        let mut s = fixture();
        let v = s.execute("project.create", &json!({"parent":parent,"name":"Website"})).unwrap();
        let path = PathBuf::from(v["path"].as_str().unwrap());
        let args = json!({"path":path});
        let screen = contract(s.doc().unwrap(), s.page().unwrap())["screens"][0].clone();
        let id = NodeId(screen["id"].as_str().unwrap().parse().unwrap());
        let f = path.join(screen["file"].as_str().unwrap());
        text(&mut s, id, "First visual change", 95.);
        assert!(s.execute("project.sync", &args).unwrap()["updated"].as_u64().unwrap() > 0);
        assert!(std::fs::read_to_string(&f).unwrap().contains("First visual change"));
        std::fs::write(&f, "custom code").unwrap();
        s.execute("project.sync", &args).unwrap();
        text(&mut s, id, "Second visual change", 105.);
        assert!(s.execute("project.sync", &args).is_err());
        assert_eq!(std::fs::read_to_string(f).unwrap(), "custom code");
    }
    #[test]
    fn project_roundtrip_preserves_layer_ids_flows_and_detects_changed_files() {
        let parent = temp("roundtrip");
        let mut s = fixture();
        let result = s.execute("project.create", &json!({"parent":parent,"name":"Website"})).unwrap();
        let path = PathBuf::from(result["path"].as_str().unwrap());
        let marker: Value = serde_json::from_str(&std::fs::read_to_string(path.join(MARKER)).unwrap()).unwrap();
        assert!(marker["flowContract"]["pending"].as_array().unwrap().is_empty());
        assert_eq!(marker["flowContract"]["interactions"].as_array().unwrap().len(), 4);
        let first = &marker["flowContract"]["screens"][0];
        let jsx = std::fs::read_to_string(path.join(first["file"].as_str().unwrap())).unwrap();
        assert!(jsx.contains("data-cami-id=") && jsx.contains("Go to details"));
        assert!(!jsx.contains("dangerouslySetInnerHTML"));
        assert_eq!(marker["styling"], "tailwind-v4");
        assert!(jsx.contains("cursor-pointer") && jsx.contains(" absolute"));
        assert!(std::fs::read_to_string(path.join("vite.config.ts")).unwrap().contains("@tailwindcss/vite"));
        assert_eq!(s.execute("project.flows", &json!({"path":path})).unwrap()["designChanged"], false);
        let file = "src/App.tsx";
        let original = s.execute("project.read", &json!({"path":path,"file":file})).unwrap()["text"].as_str().unwrap().to_string();
        s.execute("project.write", &json!({"path":path,"file":file,"text":"// user edit","expected":original})).unwrap();
        assert!(s.execute("project.write", &json!({"path":path,"file":file,"text":"// stale","expected":original})).is_err());
        assert_eq!(std::fs::read_to_string(path.join(file)).unwrap(), "// user edit");
        assert!(s.execute("project.create", &json!({"parent":parent,"name":"Website"})).is_err());
        assert_eq!(std::fs::read_to_string(path.join(file)).unwrap(), "// user edit");
        let source = marker["flowContract"]["interactions"][0]["source"].as_str().unwrap().parse::<u64>().unwrap();
        s.execute("proto.interaction.clear", &json!({"ids":[source]})).unwrap();
        assert_eq!(s.execute("project.flows", &json!({"path":path})).unwrap()["designChanged"], true);
        let _ = std::fs::remove_dir_all(parent);
    }
    #[test]
    fn project_paths_are_confined_and_new_files_require_an_explicit_expectation() {
        let parent = temp("confinement");
        let mut s = fixture();
        let created = s.execute("project.create", &json!({"parent":parent,"name":"App"})).unwrap();
        let path = created["path"].as_str().unwrap();
        for file in ["../outside.txt", "/tmp/outside.txt", "src/../../escape.txt", ".env.local", "node_modules/pkg.js"] {
            assert!(s.execute("project.write", &json!({"path":path,"file":file,"text":"bad","expected":null})).is_err());
        }
        assert!(s.execute("project.write", &json!({"path":path,"file":"src/new.ts","text":"new"})).is_err());
        s.execute("project.mkdir", &json!({"path":path,"directory":"src/widgets"})).unwrap();
        s.execute("project.write", &json!({"path":path,"file":"src/widgets/test.ts","text":"export const n=1;","expected":null})).unwrap();
        let outside = temp("outside");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, Path::new(path).join("escape")).unwrap();
            assert!(s.execute("project.write", &json!({"path":path,"file":"escape/no.txt","text":"bad","expected":null})).is_err());
        }
        let roots = Arc::new(fa::Roots::new(&[outside.to_string_lossy().into_owned()], &[outside.to_string_lossy().into_owned()]).unwrap());
        fa::confined(Some(&roots), || assert!(s.execute("project.read", &json!({"path":path,"file":"src/App.tsx"})).is_err()));
        assert!(!outside.join("no.txt").exists());
        let _ = std::fs::remove_dir_all(parent);
        let _ = std::fs::remove_dir_all(outside);
    }
    #[test]
    fn project_smoke_fixture_is_runnable_and_unimplemented_actions_stay_visible() {
        let parent = temp("browser");
        let mut s = fixture();
        let created = s.execute("project.create", &json!({"parent":parent,"name":"Smoke"})).unwrap();
        println!("PROJECT_SMOKE_PATH={}", created["path"].as_str().unwrap());
        let page = s.page().unwrap();
        let doc = s.doc_mut().unwrap();
        let target = doc.nodes().find(|n| !n.interactions.is_empty()).unwrap().id;
        doc.get_mut(target).unwrap().interactions[0].actions.push(figcraft_doc::proto::Action::SetVariable {
            variable: "demo".into(),
            value: json!(true),
            expr: None,
        });
        assert!(!contract(doc, page)["pending"].as_array().unwrap().is_empty());
    }
}
