//! Applications installées et icônes (fichiers, icônes d'applications, rendu PNG).

use crate::conf;
use kitcontrol_common::{split_cmd, AppInfo};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const IMG_EXT: &[&str] = &["svg", "png", "jpg", "jpeg", "webp", "gif"];

pub(crate) fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

fn desktop_dirs() -> Vec<PathBuf> {
    let h = home();
    vec![
        h.join(".local/share/applications"),
        "/usr/share/applications".into(),
        "/usr/local/share/applications".into(),
        h.join(".local/share/flatpak/exports/share/applications"),
        "/var/lib/flatpak/exports/share/applications".into(),
    ]
}

fn icon_roots() -> Vec<PathBuf> {
    let h = home();
    vec![
        h.join(".local/share/icons"),
        "/usr/share/icons".into(),
        h.join(".local/share/flatpak/exports/share/icons"),
        "/var/lib/flatpak/exports/share/icons".into(),
    ]
}

const THEMES: &[&str] = &["breeze-dark", "breeze", "Papirus-Dark", "Papirus", "hicolor", "Adwaita"];

/// Nom du thème d'icônes choisi sur le système (KDE, sinon GNOME/GTK). Lu rapidement : appelé à chaque /api/rev.
pub fn nom_theme_actif() -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let h = home();
    let lire = |f: PathBuf, groupe: &str, cle: &str| -> Option<String> {
        let txt = fs::read_to_string(f).ok()?;
        let mut dedans = false;
        for l in txt.lines().map(str::trim) {
            if l.starts_with('[') {
                dedans = l == groupe;
            } else if dedans {
                if let Some(v) = l.strip_prefix(cle).and_then(|r| r.trim_start().strip_prefix('=')) {
                    let v = v.trim().trim_matches('"').to_string();
                    if !v.is_empty() {
                        return Some(v);
                    }
                }
            }
        }
        None
    };
    let kde = lire(h.join(".config/kdeglobals"), "[Icons]", "Theme");
    let bureau = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase();
    if kde.is_some() && (bureau.contains("KDE") || bureau.is_empty()) {
        return kde;
    }
    // GNOME et dérivés : gsettings (gardé 5 s en mémoire), sinon réglages GTK
    static GS: OnceLock<Mutex<(std::time::Instant, Option<String>)>> = OnceLock::new();
    let gs = GS.get_or_init(|| Mutex::new((std::time::Instant::now() - std::time::Duration::from_secs(60), None)));
    let mut g = gs.lock().unwrap();
    if g.0.elapsed().as_secs() >= 5 {
        g.1 = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "icon-theme"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string())
            .filter(|v| !v.is_empty());
        g.0 = std::time::Instant::now();
    }
    g.1.clone()
        .or_else(|| lire(h.join(".config/gtk-3.0/settings.ini"), "[Settings]", "gtk-icon-theme-name"))
        .or(kde)
}

/// Thèmes à parcourir : thème actif, ceux dont il hérite (Inherits=), puis les thèmes courants.
fn themes() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut a_voir: Vec<String> = nom_theme_actif().into_iter().collect();
    while let Some(t) = a_voir.pop() {
        if v.contains(&t) || v.len() > 12 {
            continue;
        }
        let herite = icon_roots()
            .into_iter()
            .map(|r| r.join(&t).join("index.theme"))
            .find_map(|f| fs::read_to_string(f).ok())
            .and_then(|txt| txt.lines().find_map(|l| l.trim().strip_prefix("Inherits=").map(str::to_string)));
        v.push(t);
        if let Some(h) = herite {
            for x in h.split(',').rev() {
                a_voir.push(x.trim().to_string());
            }
        }
    }
    for t in THEMES {
        if !v.iter().any(|x| x == t) {
            v.push(t.to_string());
        }
    }
    v
}

fn parse_desktop(p: &Path) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let Ok(txt) = fs::read_to_string(p) else { return m };
    let mut main = false;
    for line in txt.lines().map(str::trim) {
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
        } else if main {
            if let Some((k, v)) = line.split_once('=') {
                m.entry(k.to_string()).or_insert_with(|| v.to_string());
            }
        }
    }
    m
}

/// Applications installées (Linux : fichiers .desktop ; Windows : menu Démarrer).
pub fn lister() -> Vec<AppInfo> {
    let mut apps: Vec<AppInfo> = if cfg!(windows) { lister_windows() } else { lister_linux() };
    apps.sort_by_key(|a| a.nom.to_lowercase());
    apps.dedup_by(|a, b| a.nom == b.nom);
    apps
}

fn lister_linux() -> Vec<AppInfo> {
    let mut vus = std::collections::HashSet::new();
    let mut apps = Vec::new();
    for d in desktop_dirs() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let nom_fichier = e.file_name().to_string_lossy().into_owned();
            let Some(id) = nom_fichier.strip_suffix(".desktop") else { continue };
            if !vus.insert(id.to_string()) {
                continue;
            }
            let m = parse_desktop(&e.path());
            if m.get("Type").map(String::as_str) != Some("Application")
                || m.get("NoDisplay").map(String::as_str) == Some("true")
                || m.get("Hidden").map(String::as_str) == Some("true")
            {
                continue;
            }
            let Some(exec) = m.get("Exec") else { continue };
            // Retire les codes %U, %f…
            let cmd: Vec<String> = split_cmd(exec).into_iter().filter(|a| !(a.len() == 2 && a.starts_with('%'))).collect();
            if cmd.is_empty() {
                continue;
            }
            let nom = m.get("Name[fr]").or_else(|| m.get("Name")).cloned().unwrap_or_else(|| id.to_string());
            apps.push(AppInfo { id: id.to_string(), nom, cmd });
        }
    }
    apps
}

fn lister_windows() -> Vec<AppInfo> {
    let mut apps = Vec::new();
    for var in ["PROGRAMDATA", "APPDATA"] {
        let Ok(base) = std::env::var(var) else { continue };
        let racine = PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs");
        let mut pile = vec![racine];
        while let Some(d) = pile.pop() {
            let Ok(rd) = fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    pile.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                    let nom = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    apps.push(AppInfo {
                        id: nom.clone(),
                        nom,
                        cmd: vec!["cmd".into(), "/c".into(), "start".into(), String::new(), p.to_string_lossy().into_owned()],
                    });
                }
            }
        }
    }
    apps
}

fn icone_desktop(app: &str) -> Option<String> {
    for d in desktop_dirs() {
        let p = d.join(format!("{app}.desktop"));
        if p.exists() {
            return parse_desktop(&p).get("Icon").cloned();
        }
    }
    let app_l = app.to_lowercase();
    for d in desktop_dirs() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().to_lowercase();
            if let Some(stem) = f.strip_suffix(".desktop") {
                if stem == app_l || stem.ends_with(&format!(".{app_l}")) {
                    return parse_desktop(&e.path()).get("Icon").cloned();
                }
            }
        }
    }
    None
}

/// Fichier d'icône d'une application (thèmes freedesktop). Linux seulement.
pub fn icone_app(app: &str) -> Option<PathBuf> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let cle = format!("{app}|{}", nom_theme_actif().unwrap_or_default());   // nouveau thème = nouvelle recherche
    if let Some(v) = cache.lock().unwrap().get(&cle) {
        return v.clone();
    }
    let r = chercher_icone_app(app);
    cache.lock().unwrap().insert(cle, r.clone());
    r
}

fn chercher_icone_app(app: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let noms: Vec<String> = [icone_desktop(app), Some(app.to_string())].into_iter().flatten().collect();
    for n in &noms {
        let p = Path::new(n);
        if p.is_absolute() && p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    for root in icon_roots() {
        for theme in themes() {
            let base = root.join(&theme);
            if !base.is_dir() {
                continue;
            }
            let mut meilleur: Option<(u32, PathBuf)> = None;
            let mut pile = vec![base];
            while let Some(d) = pile.pop() {
                let Ok(rd) = fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        pile.push(p);
                        continue;
                    }
                    let ds = d.to_string_lossy();
                    if !ds.contains("/apps") {
                        continue;
                    }
                    let f = e.file_name().to_string_lossy().into_owned();
                    for n in &noms {
                        for (ext, bonus) in [(".svg", 10_000), (".png", 0)] {
                            if f == format!("{n}{ext}") {
                                let taille = ds
                                    .split('/')
                                    .filter_map(|s| s.split('x').next()?.parse::<u32>().ok())
                                    .last()
                                    .unwrap_or(0);
                                let score = bonus + taille;
                                if meilleur.as_ref().map_or(true, |(s, _)| score > *s) {
                                    meilleur = Some((score, p.clone()));
                                }
                            }
                        }
                    }
                }
            }
            if let Some((_, p)) = meilleur {
                return Some(p);
            }
        }
    }
    noms.iter()
        .flat_map(|n| ["svg", "png"].map(|e| PathBuf::from(format!("/usr/share/pixmaps/{n}.{e}"))))
        .find(|p| p.is_file())
}

/// Fichier d'une icône du dossier utilisateur ou des icônes fournies.
pub fn fichier_icone(nom: &str) -> Option<PathBuf> {
    let nom = Path::new(nom).file_name()?;
    [Some(conf::user_icons()), conf::find_data("icons")]
        .into_iter()
        .flatten()
        .map(|d| d.join(nom))
        .find(|p| p.is_file())
}

pub fn lister_icones() -> Vec<String> {
    let mut v: Vec<String> = [Some(conf::user_icons()), conf::find_data("icons")]
        .into_iter()
        .flatten()
        .filter_map(|d| fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.rsplit('.').next().is_some_and(|x| IMG_EXT.contains(&x.to_lowercase().as_str())))
        .filter(|n| n != "kitcontrol.svg")
        .collect();
    v.sort();
    v.dedup();
    v
}

static RENDUS: OnceLock<Mutex<HashMap<(String, u32), Option<Vec<u8>>>>> = OnceLock::new();

pub fn vider_cache() {
    if let Some(c) = RENDUS.get() {
        c.lock().unwrap().clear();
    }
}

/// Icône rendue en PNG carré de `taille` px (le téléphone n'a qu'à décoder un PNG).
pub fn rendu_png(spec: &str, taille: u32) -> Option<Vec<u8>> {
    let taille = taille.clamp(16, 256);
    let cache = RENDUS.get_or_init(Default::default);
    let cle = (spec.to_string(), taille);
    if let Some(v) = cache.lock().unwrap().get(&cle) {
        return v.clone();
    }
    let chemin = match spec.strip_prefix("app:") {
        Some(app) => icone_app(app),
        None => fichier_icone(spec),
    };
    let r = chemin.and_then(|p| rendre(&p, taille));
    cache.lock().unwrap().insert(cle, r.clone());
    r
}

fn rendre(p: &Path, taille: u32) -> Option<Vec<u8>> {
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    if ext == "svg" || ext == "svgz" {
        let data = fs::read(p).ok()?;
        let mut opt = resvg::usvg::Options::default();
        opt.fontdb_mut().load_system_fonts();
        let tree = resvg::usvg::Tree::from_data(&data, &opt).ok()?;
        let s = tree.size();
        let echelle = taille as f32 / s.width().max(s.height());
        let mut pix = resvg::tiny_skia::Pixmap::new(taille, taille)?;
        let dx = (taille as f32 - s.width() * echelle) / 2.0;
        let dy = (taille as f32 - s.height() * echelle) / 2.0;
        let t = resvg::tiny_skia::Transform::from_scale(echelle, echelle).post_translate(dx, dy);
        resvg::render(&tree, t, &mut pix.as_mut());
        pix.encode_png().ok()
    } else {
        let img = image::open(p).ok()?;
        let img = if img.width() > taille || img.height() > taille {
            img.resize(taille, taille, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(out.into_inner())
    }
}
