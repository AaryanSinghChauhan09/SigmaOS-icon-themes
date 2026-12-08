#![forbid(unsafe_code)]
//! SigmaOS-icon-themes: freedesktop icon theme management.
//!
//! Parses `index.theme` files (Icon Theme Specification), enumerates
//! installed themes under the XDG icon dirs, lists contexts/size
//! directories, and looks up icon files by name with theme inheritance.
//!
//! Env overrides (tests):
//!   SIGMAOS_ICON_DIRS — colon-separated theme search dirs
//!                       (default: $HOME/.icons:$XDG_DATA_HOME/icons:/usr/share/icons...)

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// An icon theme parsed from index.theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconTheme {
    pub name: String,
    pub comment: Option<String>,
    pub hidden: bool,
    /// Parent themes for inheritance (Inherits=).
    pub inherits: Vec<String>,
    /// Directory entries: name → Directory struct data.
    pub directories: Vec<IconDir>,
    /// Context → sizes claimed (for quick lookup).
    pub contexts: BTreeMap<String, Vec<String>>,
}

/// One [Icon Directory] stanza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconDir {
    pub name: String,
    pub size: u32,
    pub scale: u32,
    pub min_size: Option<u32>,
    pub max_size: Option<u32>,
    pub context: Option<String>,
    pub type_: Option<String>,
    pub theme: Option<String>,
}

impl IconDir {
    /// Whether this dir can serve an icon of `size` px (approx).
    pub fn covers(&self, size: u32) -> bool {
        if let (Some(lo), Some(hi)) = (self.min_size, self.max_size) {
            return size >= lo && size <= hi;
        }
        // Without min/max, exact size match or scale bucket.
        self.size == size
    }
}

#[derive(Debug)]
pub enum ThemeError {
    Io(std::io::Error),
    Parse(String),
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Parse(m) => write!(f, "parse error: {m}"),
        }
    }
}

impl std::error::Error for ThemeError {}

impl From<std::io::Error> for ThemeError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// Parse index.theme content per freedesktop icon theme spec.
pub fn parse_index_theme(text: &str, fallback_name: &str) -> Result<IconTheme, ThemeError> {
    let mut theme = IconTheme {
        name: fallback_name.to_string(),
        comment: None,
        hidden: false,
        inherits: Vec::new(),
        directories: Vec::new(),
        contexts: BTreeMap::new(),
    };
    let mut current_dir: Option<IconDir> = None;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            // Flush pending dir.
            if let Some(d) = current_dir.take() {
                theme
                    .contexts
                    .entry(d.context.clone().unwrap_or_else(|| "Other".into()))
                    .or_default()
                    .push(d.name.clone());
                theme.directories.push(d);
            }
            let section = &line[1..line.len() - 1];
            if section == "Icon Theme" {
                continue;
            } else if section == "Icon Directory" {
                current_dir = Some(IconDir {
                    name: String::new(),
                    size: 0,
                    scale: 1,
                    min_size: None,
                    max_size: None,
                    context: None,
                    type_: None,
                    theme: None,
                });
            } else if section.contains('/') || section.contains('x') {
                // Legacy/common format: [16x16/apps] directory sections.
                current_dir = Some(IconDir {
                    name: section.to_string(),
                    size: 0,
                    scale: 1,
                    min_size: None,
                    max_size: None,
                    context: None,
                    type_: None,
                    theme: None,
                });
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = unquote(v);

        if let Some(d) = current_dir.as_mut() {
            match key {
                "Directory" => d.name = val,
                "Size" => d.size = val.parse().unwrap_or(0),
                "Scale" => d.scale = val.parse().unwrap_or(1),
                "MinSize" => d.min_size = val.parse().ok(),
                "MaxSize" => d.max_size = val.parse().ok(),
                "Context" => d.context = Some(val),
                "Type" => d.type_ = Some(val),
                "Theme" => d.theme = Some(val),
                _ => {}
            }
            continue;
        }

        match key {
            "Name" => theme.name = val,
            "Comment" => theme.comment = Some(val),
            "Hidden" => theme.hidden = val == "true",
            "Inherits" => {
                theme.inherits = val
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            _ => {}
        }
    }
    if let Some(d) = current_dir.take() {
        theme
            .contexts
            .entry(d.context.clone().unwrap_or_else(|| "Other".into()))
            .or_default()
            .push(d.name.clone());
        theme.directories.push(d);
    }
    Ok(theme)
}

/// Icon theme search dirs (XDG icon theme spec order).
pub fn theme_dirs() -> Vec<PathBuf> {
    if let Ok(custom) = std::env::var("SIGMAOS_ICON_DIRS") {
        return custom.split(':').map(PathBuf::from).collect();
    }
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join(".icons"));
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            dirs.push(Path::new(&xdg).join("icons"));
        } else {
            dirs.push(Path::new(&home).join(".local/share/icons"));
        }
    }
    dirs.push(PathBuf::from("/usr/local/share/icons"));
    dirs.push(PathBuf::from("/usr/share/icons"));
    dirs
}

/// A discovered installed theme.
#[derive(Debug, Clone)]
pub struct InstalledTheme {
    pub name: String,
    pub path: PathBuf,
    pub index: Option<IconTheme>,
}

/// Enumerate installed themes (dirs containing index.theme or
/// inheriting-only dirs are still listed).
pub fn installed_themes() -> Vec<InstalledTheme> {
    let mut out = Vec::new();
    for base in theme_dirs() {
        let Ok(rd) = fs::read_dir(&base) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let idx = p.join("index.theme");
            let index = fs::read_to_string(&idx)
                .ok()
                .and_then(|t| parse_index_theme(&t, &e.file_name().to_string_lossy()).ok());
            out.push(InstalledTheme {
                name: e.file_name().to_string_lossy().to_string(),
                path: p,
                index,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Load a theme by name from the search path.
pub fn load_theme(name: &str) -> Result<IconTheme, ThemeError> {
    for t in installed_themes() {
        if t.name == name {
            if let Some(idx) = t.index {
                return Ok(idx);
            }
            return Err(ThemeError::Parse(format!("{name}: bad index.theme")));
        }
    }
    Err(ThemeError::Io(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!("theme '{name}' not installed"),
    )))
}

/// Look up an icon file: search theme dirs (scaled first), then
/// theme inheritance chain. Returns first existing path.
pub fn lookup_icon(theme_name: &str, icon_name: &str, size: u32) -> Option<PathBuf> {
    let mut chain = vec![theme_name.to_string()];
    if let Ok(t) = load_theme(theme_name) {
        chain.extend(t.inherits.iter().cloned());
    }
    for tname in chain {
        for base in theme_dirs() {
            let theme_dir = base.join(&tname);
            // Prefer scaled dir (size@scale) then exact size dir.
            for cand in [
                theme_dir.join(format!("{size}@2x/{icon_name}.png")),
                theme_dir.join(format!("{size}x{size}/{icon_name}.png")),
                theme_dir.join(format!("{size}/{icon_name}.png")),
                theme_dir.join(format!("scalable/{icon_name}.svg")),
                theme_dir.join(format!("scalable/{icon_name}.png")),
            ] {
                if cand.is_file() {
                    return Some(cand);
                }
            }
            // Fallback: scan size dirs and their context subdirs
            // (e.g. 48x48/apps/edit.png).
            if let Ok(rd) = fs::read_dir(&theme_dir) {
                for e in rd.flatten() {
                    let sub = e.path();
                    if !sub.is_dir() {
                        continue;
                    }
                    let cand = sub.join(format!("{icon_name}.png"));
                    if cand.is_file() {
                        return Some(cand);
                    }
                    if let Ok(rd2) = fs::read_dir(&sub) {
                        for e2 in rd2.flatten() {
                            let cand = e2.path().join(format!("{icon_name}.png"));
                            if cand.is_file() {
                                return Some(cand);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[Icon Theme]
Name=Adwaita
Comment=Default theme
Inherits=gnome,hicolor

[Icon Directory]
Directory=48x48/apps
Size=48
Context=Applications
Type=Fixed

[Icon Directory]
Directory=scalable/apps
Size=48
Scale=2
MinSize=1
MaxSize=256
Context=Applications
Type=Scalable
";

    #[test]
    fn test_parse_index_theme() {
        let t = parse_index_theme(SAMPLE, "fallback").unwrap();
        assert_eq!(t.name, "Adwaita");
        assert_eq!(t.inherits, vec!["gnome", "hicolor"]);
        assert_eq!(t.directories.len(), 2);
        assert_eq!(t.directories[0].size, 48);
        assert_eq!(t.directories[0].context.as_deref(), Some("Applications"));
        assert_eq!(t.directories[1].scale, 2);
        assert_eq!(t.directories[1].max_size, Some(256));
        assert!(t.contexts.contains_key("Applications"));
    }

    #[test]
    fn test_parse_legacy_dir_sections() {
        // Real-world format (Adwaita/hicolor): [size/context] sections.
        let text = "\
[Icon Theme]
Name=Hicolor

[16x16/apps]
Context=Applications
Size=16
Type=Fixed

[scalable/apps]
Context=Applications
Size=48
Scale=2
Type=Scalable
";
        let t = parse_index_theme(text, "hicolor").unwrap();
        assert_eq!(t.directories.len(), 2);
        assert_eq!(t.directories[0].name, "16x16/apps");
        assert_eq!(t.directories[0].size, 16);
        assert_eq!(t.directories[0].context.as_deref(), Some("Applications"));
        assert_eq!(t.directories[1].scale, 2);
        assert!(t.contexts["Applications"].contains(&"scalable/apps".to_string()));
    }

    #[test]
    fn test_lookup_icon_fixture() {
        let root = std::env::temp_dir().join(format!("sigmaos-icons-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let theme = root.join("hicolor/48x48/apps");
        fs::create_dir_all(&theme).unwrap();
        fs::write(
            root.join("hicolor/index.theme"),
            "[Icon Theme]\nName=Hicolor\nInherits=\n",
        )
        .unwrap();
        fs::write(theme.join("edit.png"), "png").unwrap();
        std::env::set_var("SIGMAOS_ICON_DIRS", &root);
        let p = lookup_icon("hicolor", "edit", 48).unwrap();
        assert!(p.ends_with("edit.png"));
        assert!(lookup_icon("hicolor", "missing", 48).is_none());
        std::env::remove_var("SIGMAOS_ICON_DIRS");
        let _ = fs::remove_dir_all(&root);
    }
}
