//! Police de l'overlay : liste des polices installées (Windows : `C:\Windows\Fonts`), chargement du fichier choisi.
//!
//! Seule l'overlay utilise la police choisie (famille egui nommée « overlay », avec la police par défaut en secours pour les
//! caractères absents) : le reste de l'application garde sa police.

use crate::LockExt as _;
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const FAMILY: &str = "overlay";
const FONT_KEY: &str = "overlay-font";
const MAX_BYTES: u64 = 25 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub family: String,
    pub path: PathBuf,
}

fn dirs() -> Vec<PathBuf> {
    let mut d = Vec::new();
    if cfg!(windows) {
        let win = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        d.push(win.join("Fonts"));
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            d.push(PathBuf::from(l).join(r"Microsoft\Windows\Fonts"));
        }
    } else {
        d.push(PathBuf::from("/usr/share/fonts"));
        d.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(h) = std::env::var_os("HOME") {
            d.push(PathBuf::from(&h).join(".fonts"));
            d.push(PathBuf::from(h).join(".local/share/fonts"));
        }
    }
    d
}

fn walk(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, out);
            }
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf")) {
            out.push(p);
        }
    }
}

/// Nom de famille d'une police « normale » (ni gras, ni italique) ; `None` pour les autres variantes ou un fichier illisible.
pub fn family_of(data: &[u8]) -> Option<String> {
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    if face.is_bold() || face.is_italic() || face.is_oblique() {
        return None;
    }
    let pick = |id: u16| {
        face.names().into_iter().filter(|n| n.name_id == id && n.is_unicode()).find_map(|n| n.to_string()).filter(|s| !s.trim().is_empty())
    };
    pick(ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| pick(ttf_parser::name_id::FAMILY)).map(|s| s.trim().to_string())
}

fn scan() -> Vec<Installed> {
    let mut files = Vec::new();
    for d in dirs() {
        walk(&d, 3, &mut files);
    }
    files.sort();
    let mut out: Vec<Installed> = Vec::new();
    for p in files {
        if std::fs::metadata(&p).map(|m| m.len() > MAX_BYTES).unwrap_or(true) {
            continue;
        }
        let Ok(data) = std::fs::read(&p) else { continue };
        let Some(family) = family_of(&data) else { continue };
        if !out.iter().any(|i| i.family.eq_ignore_ascii_case(&family)) {
            out.push(Installed { family, path: p });
        }
    }
    out.sort_by_key(|i| i.family.to_lowercase());
    out
}

/// Polices installées, triées par nom (l'analyse des fichiers ne se fait qu'une fois).
pub fn installed() -> &'static [Installed] {
    static LIST: OnceLock<Vec<Installed>> = OnceLock::new();
    LIST.get_or_init(scan)
}

/// Octets du fichier de la famille demandée.
pub fn load(family: &str) -> Option<Vec<u8>> {
    let i = installed().iter().find(|i| i.family.eq_ignore_ascii_case(family))?;
    std::fs::read(&i.path).ok()
}

/// Famille egui à employer pour dessiner l'overlay.
pub fn family(active: bool) -> FontFamily {
    if active { FontFamily::Name(FAMILY.into()) } else { FontFamily::Proportional }
}

/// Définitions de polices : celles par défaut d'egui, plus (si `bytes`) la famille « overlay ».
pub fn definitions(bytes: Option<Vec<u8>>) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    super::kit::add_fonts(&mut defs);
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut chain = Vec::new();
    if let Some(b) = bytes {
        defs.font_data.insert(FONT_KEY.into(), Arc::new(FontData::from_owned(b)));
        chain.push(FONT_KEY.to_string());
    }
    // La famille nommée doit toujours exister (même vide de police choisie) : l'utiliser sans l'avoir déclarée fait planter egui.
    chain.extend(fallback);
    defs.families.insert(FontFamily::Name(FAMILY.into()), chain);
    defs
}

/// Applique la police choisie à l'application (une seule fois par changement). Retourne `true` quand la famille « overlay » est
/// prête à l'emploi (déclarée depuis une image au moins : egui n'applique les polices qu'au début de l'image suivante).
pub fn ensure(ctx: &egui::Context, wanted: &str) -> bool {
    struct State {
        applied: Option<String>,
        ready: bool,
        /// La police demandée a été installée dans l'image précédente.
        pending: bool,
        loaded: bool,
    }
    static ST: Mutex<State> = Mutex::new(State { applied: None, ready: false, pending: false, loaded: false });
    let mut st = ST.relock();
    if st.applied.as_deref() != Some(wanted) {
        let bytes = (!wanted.is_empty()).then(|| load(wanted)).flatten();
        st.loaded = bytes.is_some();
        ctx.set_fonts(definitions(bytes));
        st.applied = Some(wanted.to_string());
        st.pending = true;
        st.ready = false;
        ctx.request_repaint();
        return false;
    }
    if st.pending {
        st.pending = false;
        st.ready = true;
        ctx.request_repaint();
    }
    st.ready && st.loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_family_is_always_declared_and_falls_back_to_the_default_fonts() {
        let none = definitions(None);
        let chain = none.families.get(&FontFamily::Name(FAMILY.into())).expect("famille déclarée même sans police choisie");
        assert_eq!(chain, none.families.get(&FontFamily::Proportional).unwrap(), "sans police choisie : la police par défaut");
        let Some(f) = installed().first() else { return }; // machine sans police installée : rien de plus à vérifier
        let bytes = load(&f.family).expect("la police listée est lisible");
        let with = definitions(Some(bytes));
        let chain = &with.families[&FontFamily::Name(FAMILY.into())];
        assert_eq!(chain[0], FONT_KEY, "la police choisie passe d'abord");
        assert!(chain.len() > 1, "la police par défaut reste en secours pour les caractères absents");
        assert!(with.font_data.contains_key(FONT_KEY));
        assert!(!with.families[&FontFamily::Proportional].contains(&FONT_KEY.to_string()), "le reste de l'application garde sa police");
    }

    #[test]
    fn installed_fonts_are_listed_once_per_family_and_sorted() {
        let l = installed();
        let mut names: Vec<String> = l.iter().map(|i| i.family.to_lowercase()).collect();
        let sorted = {
            let mut s = names.clone();
            s.sort();
            s
        };
        assert_eq!(names, sorted);
        names.dedup();
        assert_eq!(names.len(), l.len(), "une seule entrée par famille");
        assert!(family_of(b"pas une police").is_none());
        assert!(load("Police Inexistante").is_none());
    }
}
