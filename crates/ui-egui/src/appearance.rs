//! Optional appearance resources for the separately packaged macOS edition.

use std::sync::OnceLock;

#[derive(Default)]
pub(crate) struct Assets {
    pub version: Option<String>,
    pub icon: Option<Vec<u8>>,
    pub inside: Option<Vec<u8>>,
    pub regular: Option<Vec<u8>>,
    pub semibold: Option<Vec<u8>>,
    pub phosphor: Option<Vec<u8>>,
}

pub(crate) fn assets() -> &'static Assets {
    static ASSETS: OnceLock<Assets> = OnceLock::new();
    ASSETS.get_or_init(load)
}

fn load() -> Assets {
    #[cfg(target_os = "macos")]
    if let Ok(exe) = std::env::current_exe()
        && let Some(contents) = exe.parent().filter(|dir| dir.ends_with("MacOS")).and_then(std::path::Path::parent)
    {
        let folder = contents.join("Resources/Appearance");
        let read = |name| std::fs::read(folder.join(name)).ok();
        return Assets {
            version: std::fs::read(contents.join("Resources/CamiVersion.txt"))
                .ok()
                .and_then(|v| String::from_utf8(v).ok())
                .map(|v| v.trim().to_owned()),
            icon: read("Dock.png"),
            inside: read("Inside.png"),
            regular: read("InterTight-Regular.ttf"),
            semibold: read("InterTight-Semibold.ttf"),
            phosphor: read("Phosphor-Light.ttf"),
        };
    }
    Assets::default()
}

/// The mark supplied by the separately packaged edition, used by the desktop window too.
pub fn app_icon() -> Option<&'static [u8]> {
    assets().icon.as_deref()
}

/// The independent edition's version, supplied by its package rather than upstream's Cargo version.
pub fn cami_version() -> Option<&'static str> {
    assets().version.as_deref()
}
