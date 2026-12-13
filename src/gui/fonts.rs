//! Font discovery. The original uses GDI fonts (Consolas by default); here the same
//! font files are loaded from the system font folders into egui. On Windows that is
//! `%WINDIR%\Fonts` (and the per-user font folder), so Consolas, Cascadia, Courier New
//! and Lucida Console are available as in the C version.

use crate::core::config::FontSettings;
use egui::{FontData, FontDefinitions, FontFamily};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const BUILTIN_FONT: &str = "Hack (built-in)";
pub const EDITOR_FAMILY: &str = "xnote-editor";

/// A monospace family and its style files.
#[derive(Debug, Clone)]
pub struct FontFace {
    pub name: String,
    pub regular: PathBuf,
    pub bold: Option<PathBuf>,
    pub italic: Option<PathBuf>,
    pub bold_italic: Option<PathBuf>,
}

impl FontFace {
    pub fn variant(&self, bold: bool, italic: bool) -> &Path {
        let pick = match (bold, italic) {
            (true, true) => self.bold_italic.as_ref().or(self.bold.as_ref()),
            (true, false) => self.bold.as_ref(),
            (false, true) => self.italic.as_ref(),
            _ => None,
        };
        pick.unwrap_or(&self.regular)
    }
}

/// (family, regular, bold, italic, bold italic) file names.
const CANDIDATES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "Consolas",
        "consola.ttf",
        "consolab.ttf",
        "consolai.ttf",
        "consolaz.ttf",
    ),
    (
        "Cascadia Mono",
        "CascadiaMono.ttf",
        "",
        "CascadiaMonoItalic.ttf",
        "",
    ),
    (
        "Cascadia Code",
        "CascadiaCode.ttf",
        "",
        "CascadiaCodeItalic.ttf",
        "",
    ),
    (
        "Courier New",
        "cour.ttf",
        "courbd.ttf",
        "couri.ttf",
        "courbi.ttf",
    ),
    ("Lucida Console", "lucon.ttf", "", "", ""),
    (
        "DejaVu Sans Mono",
        "DejaVuSansMono.ttf",
        "DejaVuSansMono-Bold.ttf",
        "DejaVuSansMono-Oblique.ttf",
        "DejaVuSansMono-BoldOblique.ttf",
    ),
    (
        "Liberation Mono",
        "LiberationMono-Regular.ttf",
        "LiberationMono-Bold.ttf",
        "LiberationMono-Italic.ttf",
        "LiberationMono-BoldItalic.ttf",
    ),
    (
        "Noto Sans Mono",
        "NotoSansMono-Regular.ttf",
        "NotoSansMono-Bold.ttf",
        "",
        "",
    ),
    (
        "Ubuntu Mono",
        "UbuntuMono-R.ttf",
        "UbuntuMono-B.ttf",
        "UbuntuMono-RI.ttf",
        "UbuntuMono-BI.ttf",
    ),
    (
        "JetBrains Mono",
        "JetBrainsMono-Regular.ttf",
        "JetBrainsMono-Bold.ttf",
        "JetBrainsMono-Italic.ttf",
        "JetBrainsMono-BoldItalic.ttf",
    ),
    ("Menlo", "Menlo.ttc", "", "", ""),
];

/// UI font (Segoe UI on Windows, like native Win32 menus and dialogs).
const UI_FONTS: &[&str] = &["segoeui.ttf", "NotoSans-Regular.ttf", "DejaVuSans.ttf"];
/// Fallbacks for symbols and CJK text.
const FALLBACK_FONTS: &[&str] = &[
    "seguisym.ttf",
    "msyh.ttc",
    "malgun.ttf",
    "YuGothR.ttc",
    "NotoSansCJK-Regular.ttc",
    "DroidSansFallbackFull.ttf",
];

pub fn font_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        v.push(windir.join("Fonts"));
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            v.push(
                PathBuf::from(l)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
    } else if cfg!(target_os = "macos") {
        v.push("/System/Library/Fonts".into());
        v.push("/Library/Fonts".into());
        if let Some(h) = dirs::home_dir() {
            v.push(h.join("Library/Fonts"));
        }
    } else {
        v.push("/usr/share/fonts".into());
        v.push("/usr/local/share/fonts".into());
        if let Some(h) = dirs::home_dir() {
            v.push(h.join(".local/share/fonts"));
            v.push(h.join(".fonts"));
        }
    }
    v
}

/// Lower-case file name -> path for every font file under the font folders.
fn index_files(dirs: &[PathBuf]) -> HashMap<String, PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut HashMap<String, PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 5 {
                    walk(&p, depth + 1, out);
                }
            } else if let Some(n) = p.file_name() {
                out.entry(n.to_string_lossy().to_lowercase()).or_insert(p);
            }
        }
    }
    let mut out = HashMap::new();
    for d in dirs {
        walk(d, 0, &mut out);
    }
    out
}

/// Font files known to this process.
pub struct FontLibrary {
    pub faces: Vec<FontFace>,
    ui_font: Option<PathBuf>,
    fallbacks: Vec<PathBuf>,
    bytes: HashMap<PathBuf, Arc<FontData>>,
}

impl FontLibrary {
    pub fn discover() -> Self {
        let idx = index_files(&font_dirs());
        let get = |n: &str| {
            if n.is_empty() {
                None
            } else {
                idx.get(&n.to_lowercase()).cloned()
            }
        };
        let faces = CANDIDATES
            .iter()
            .filter_map(|(name, r, b, i, bi)| {
                Some(FontFace {
                    name: name.to_string(),
                    regular: get(r)?,
                    bold: get(b),
                    italic: get(i),
                    bold_italic: get(bi),
                })
            })
            .collect();
        FontLibrary {
            faces,
            ui_font: UI_FONTS.iter().find_map(|n| get(n)),
            fallbacks: FALLBACK_FONTS.iter().filter_map(|n| get(n)).collect(),
            bytes: HashMap::new(),
        }
    }

    /// Names for the Font dialog (system fonts first, the built-in font last).
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.faces.iter().map(|f| f.name.clone()).collect();
        v.push(BUILTIN_FONT.to_string());
        v
    }

    pub fn find(&self, name: &str) -> Option<&FontFace> {
        self.faces
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(name))
    }

    fn load(&mut self, p: &Path) -> Option<Arc<FontData>> {
        if let Some(d) = self.bytes.get(p) {
            return Some(d.clone());
        }
        let data = Arc::new(FontData::from_owned(std::fs::read(p).ok()?));
        self.bytes.insert(p.to_path_buf(), data.clone());
        Some(data)
    }

    /// Builds egui font definitions with the chosen editor font.
    pub fn definitions(&mut self, font: &FontSettings) -> FontDefinitions {
        let mut defs = FontDefinitions::default();
        let mut fallback_names = Vec::new();
        for (i, p) in self.fallbacks.clone().iter().enumerate() {
            if let Some(d) = self.load(p) {
                let n = format!("fallback-{i}");
                defs.font_data.insert(n.clone(), d);
                fallback_names.push(n);
            }
        }
        if let Some(p) = self.ui_font.clone() {
            if let Some(d) = self.load(&p) {
                defs.font_data.insert("ui".into(), d);
                defs.families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .insert(0, "ui".into());
            }
        }
        let mut editor_family: Vec<String> = Vec::new();
        let chosen = self
            .find(&font.name)
            .or_else(|| {
                if font.name == BUILTIN_FONT {
                    None
                } else {
                    self.find("Consolas")
                }
            })
            .cloned();
        if let Some(face) = chosen {
            let path = face.variant(font.bold, font.italic).to_path_buf();
            if let Some(d) = self.load(&path) {
                defs.font_data.insert("editor".into(), d);
                editor_family.push("editor".into());
            }
        }
        let mono = defs
            .families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default();
        editor_family.extend(mono);
        editor_family.extend(fallback_names.iter().cloned());
        defs.families
            .insert(FontFamily::Name(EDITOR_FAMILY.into()), editor_family);
        let prop = defs.families.entry(FontFamily::Proportional).or_default();
        prop.extend(fallback_names);
        defs
    }
}
