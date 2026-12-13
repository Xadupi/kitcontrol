//! Types partagés entre le serveur, la fenêtre de réglages et l'appli Android.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod polices;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Port vu par le téléphone : `adb reverse tcp:PHONE_PORT tcp:<port du PC>`.
pub const PHONE_PORT: u16 = 8765;
pub const ANDROID_PACKAGE: &str = "fr.xadupi.kitcontrol";

pub const DEFAULT_CONFIG_LINUX: &str = include_str!("../../../config.default.json");
pub const DEFAULT_CONFIG_WINDOWS: &str = include_str!("../../../config.default.windows.json");

// ------------------------------------------------------------------ config

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub serveur: Serveur,
    pub telephone: Telephone,
    pub affichage: Affichage,
    pub actions: Vec<Action>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Serveur {
    pub port: u16,
    pub disque: String,
    pub capteur_temp_cpu: String,
    pub capteur_temp_gpu: String,
    /// Intégration OBS (obs-websocket v5).
    pub obs: bool,
    pub obs_port: u16,
    pub obs_mot_de_passe: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Telephone {
    pub paysage: bool,
    pub luminosite_jour: u8,
    pub luminosite_nuit: u8,
    pub nuit_debut: u8,
    pub nuit_fin: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Affichage {
    pub rafraichissement_ms: u64,
    pub format_24h: bool,
    pub afficher_secondes: bool,
    pub cartes: Vec<String>,
    pub seuil_orange: f32,
    pub seuil_rouge: f32,
    pub musique: bool,
    pub colonnes_boutons: u32,
    /// Rangées de boutons par page (0 = automatique selon la taille de l'écran).
    pub rangees_boutons: u32,
    pub afficher_libelles: bool,
    pub couleurs: Couleurs,
    pub icones_cartes: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Couleurs {
    pub fond: String,
    pub carte: String,
    pub texte: String,
    pub secondaire: String,
    pub accent: String,
    pub orange: String,
    pub rouge: String,
    pub nuit: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub icone: String,
    /// Commande (argv). Actions intégrées : `["@touche", "lecture|suivant|precedent|muet|volume+|volume-"]`,
    /// `["@admin"]`, `["@verrouiller"]`.
    pub cmd: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self { serveur: Serveur::default(), telephone: Telephone::default(), affichage: Affichage::default(), actions: Vec::new() }
    }
}

impl Config {
    /// Config fournie (config.default*.json), avec ses boutons.
    pub fn par_defaut() -> Self {
        let txt = if cfg!(windows) { DEFAULT_CONFIG_WINDOWS } else { DEFAULT_CONFIG_LINUX };
        serde_json::from_str(txt).expect("config par défaut invalide")
    }
}
impl Default for Serveur {
    fn default() -> Self {
        Self { port: 8765, disque: String::new(), capteur_temp_cpu: String::new(), capteur_temp_gpu: String::new(), obs: true, obs_port: 4455, obs_mot_de_passe: String::new() }
    }
}
impl Default for Telephone {
    fn default() -> Self {
        Self { paysage: true, luminosite_jour: 60, luminosite_nuit: 8, nuit_debut: 22, nuit_fin: 7 }
    }
}
impl Default for Affichage {
    fn default() -> Self {
        Self {
            rafraichissement_ms: 2000,
            format_24h: true,
            afficher_secondes: false,
            cartes: CARTES.iter().take(6).map(|(k, _)| k.to_string()).collect(),
            seuil_orange: 75.0,
            seuil_rouge: 90.0,
            musique: true,
            colonnes_boutons: 4,
            rangees_boutons: 0,
            afficher_libelles: true,
            couleurs: Couleurs::default(),
            icones_cartes: BTreeMap::new(),
        }
    }
}
impl Default for Couleurs {
    fn default() -> Self {
        Self {
            fond: "#0d0f12".into(),
            carte: "#171a1f".into(),
            texte: "#e6e8eb".into(),
            secondaire: "#8a919a".into(),
            accent: "#4f9dff".into(),
            orange: "#f5a623".into(),
            rouge: "#ff5c5c".into(),
            nuit: "#b9a58a".into(),
        }
    }
}

/// Specs disponibles (clé, titre).
pub const CARTES: &[(&str, &str)] = &[
    ("cpu", "CPU"),
    ("ram", "RAM"),
    ("disque", "Disque"),
    ("batterie", "Batterie"),
    ("reseau", "Réseau"),
    ("gpu", "GPU"),
    ("uptime", "Allumé"),
];

pub fn titre_carte(key: &str) -> &'static str {
    CARTES.iter().find(|(k, _)| *k == key).map(|(_, t)| *t).unwrap_or("?")
}

impl Config {
    /// Vérifie la config avant enregistrement.
    pub fn valider(&self) -> Result<(), String> {
        let mut ids = std::collections::HashSet::new();
        for a in &self.actions {
            if a.id.is_empty() || !a.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Err(format!("id d'action invalide : « {} » (lettres, chiffres, - ou _)", a.id));
            }
            if !ids.insert(&a.id) {
                return Err(format!("id d'action en double : « {} »", a.id));
            }
            if a.cmd.is_empty() || a.cmd[0].trim().is_empty() {
                return Err(format!("action « {} » : commande vide", a.label));
            }
        }
        if self.serveur.port < 1024 {
            return Err("le port doit être ≥ 1024".into());
        }
        Ok(())
    }

    /// Partie de la config envoyée au téléphone (sans les commandes).
    pub fn publique(&self) -> PublicConfig {
        PublicConfig {
            telephone: self.telephone.clone(),
            affichage: self.affichage.clone(),
            actions: self
                .actions
                .iter()
                .map(|a| PublicAction {
                    id: a.id.clone(),
                    label: a.label.clone(),
                    icone: a.icone.clone(),
                    obs: if a.cmd.first().map(String::as_str) == Some("@obs") { a.cmd[1..].join(" ") } else { String::new() },
                    kituber: if a.cmd.first().map(String::as_str) == Some("@kituber") { a.cmd[1..].join(" ") } else { String::new() },
                })
                .collect(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct PublicConfig {
    pub telephone: Telephone,
    pub affichage: Affichage,
    pub actions: Vec<PublicAction>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct PublicAction {
    pub id: String,
    pub label: String,
    pub icone: String,
    /// Commande OBS du bouton (« enregistrer », « scene Jeu »…) : le téléphone l'allume selon l'état d'OBS.
    pub obs: String,
    /// Commande KiTuber du bouton (« muet », « expression sourire »…) : allumé selon l'état de KiTuber.
    pub kituber: String,
}

// ------------------------------------------------------------------ mesures

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Stats {
    pub cpu: f32,
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub ram: f32,
    pub ram_used: f32,
    pub ram_total: f32,
    pub disk: f32,
    pub disk_free: f32,
    pub down: f64,
    pub up: f64,
    pub battery: Option<f32>,
    pub plugged: Option<bool>,
    pub uptime: u64,
    pub media: Media,
    pub obs: Option<ObsEtat>,
    /// État de KiTuber (None s'il ne tourne pas ou qu'aucun bouton @kituber n'existe).
    pub kituber: Option<KituberEtat>,
    /// Boutons bascule actuellement « allumés » (ids) : son ou micro coupé (`wpctl set-mute … toggle`,
    /// `@touche muet`), lecture en cours (`@touche lecture`).
    pub actifs: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct KituberEtat {
    pub muet: bool,
    pub sourdine: bool,
    pub suivi: bool,
    /// Expression forcée, vide en automatique.
    pub expression: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ObsEtat {
    pub enregistre: bool,
    pub pause: bool,
    pub diffuse: bool,
    pub scene: String,
    /// Durée de l'enregistrement « HH:MM:SS ».
    pub duree: String,
    /// Sources (des boutons @obs muet) actuellement coupées.
    pub muets: Vec<String>,
    /// Sources (des boutons @obs cacher) masquées dans la scène en cours.
    pub caches: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Media {
    pub status: String,
    pub title: String,
    pub artist: String,
    /// Adresse de la pochette (mpris:artUrl), vide s'il n'y en a pas.
    /// Le téléphone la récupère redimensionnée via `/api/pochette`.
    pub art: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct PhoneStatus {
    pub connecte: bool,
    pub etat: String,
    pub modele: Option<String>,
    pub batterie: Option<u8>,
    pub appli: Option<String>,
    pub apk: bool,
    pub version_apk: String,
    pub installation: Installation,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Installation {
    /// "", "en cours", "ok" ou "erreur"
    pub etat: String,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ServerStatus {
    pub telephone: PhoneStatus,
    pub config: String,
    pub version: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct AppInfo {
    pub id: String,
    pub nom: String,
    pub cmd: Vec<String>,
}

// ------------------------------------------------------------------ outils

/// Type d'icône d'après sa valeur dans la config.
#[derive(Debug, PartialEq)]
pub enum Icone<'a> {
    Aucune,
    /// Émoji ou texte, dessiné tel quel.
    Texte(&'a str),
    /// Image servie par `/api/icone` (fichier du dossier icons/ ou `app:nom`).
    Image(&'a str),
}

pub fn icone(v: &str) -> Icone<'_> {
    let v = v.trim();
    let lower = v.to_ascii_lowercase();
    if v.is_empty() {
        Icone::Aucune
    } else if v.starts_with("app:")
        || [".svg", ".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|e| lower.ends_with(e))
    {
        Icone::Image(v)
    } else {
        Icone::Texte(v)
    }
}

/// `#rrggbb` → [r, g, b]
pub fn couleur(hex: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
    [p(0), p(2), p(4)]
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn est_nuit(heure: u8, debut: u8, fin: u8) -> bool {
    if debut > fin {
        heure >= debut || heure < fin
    } else {
        heure >= debut && heure < fin
    }
}

/// Découpe une ligne de commande façon shell (guillemets simples/doubles).
pub fn split_cmd(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut q, mut has) = (Vec::new(), String::new(), None, false);
    for c in s.chars() {
        match q {
            Some(qc) if c == qc => q = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                q = Some(c);
                has = true
            }
            None if c.is_whitespace() => {
                if !cur.is_empty() || has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            None => cur.push(c),
        }
    }
    if !cur.is_empty() || has {
        out.push(cur);
    }
    out
}

pub fn join_cmd(a: &[String]) -> String {
    a.iter()
        .map(|x| {
            if x.is_empty() || x.chars().any(|c| c.is_whitespace() || "\"'\\".contains(c)) {
                format!("'{}'", x.replace('\'', "'\\''"))
            } else {
                x.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn debit(b: f64) -> String {
    if b > 1048576.0 {
        format!("{:.1}M", b / 1048576.0)
    } else if b > 1024.0 {
        format!("{:.0}K", b / 1024.0)
    } else {
        format!("{b:.0}o")
    }
}

pub fn duree(s: u64) -> String {
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 { format!("{d}j {h}h{m:02}") } else { format!("{h}h{m:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configs_par_defaut_valides() {
        for txt in [DEFAULT_CONFIG_LINUX, DEFAULT_CONFIG_WINDOWS] {
            let c: Config = serde_json::from_str(txt).unwrap();
            c.valider().unwrap();
        }
    }

    #[test]
    fn decoupe_commandes() {
        assert_eq!(split_cmd("sh -c 'exec kituber'"), vec!["sh", "-c", "exec kituber"]);
        assert_eq!(split_cmd(r#"cmd /c start "" x"#), vec!["cmd", "/c", "start", "", "x"]);
        let v = vec!["a b".to_string(), "c".into(), "".into()];
        assert_eq!(split_cmd(&join_cmd(&v)), v);
    }

    #[test]
    fn types_icones() {
        assert_eq!(icone("app:firefox"), Icone::Image("app:firefox"));
        assert_eq!(icone("verrou.SVG"), Icone::Image("verrou.SVG"));
        assert_eq!(icone("🎮"), Icone::Texte("🎮"));
        assert_eq!(icone(" "), Icone::Aucune);
    }

    #[test]
    fn nuit() {
        assert!(est_nuit(23, 22, 7) && est_nuit(3, 22, 7) && !est_nuit(12, 22, 7));
        assert!(est_nuit(14, 13, 15) && !est_nuit(16, 13, 15));
    }
}

// ------------------------------------------------------------------ mise en page du téléphone

/// Rectangle (en points), origine en haut à gauche.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Zone {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Zone {
    pub fn bas(&self) -> f32 {
        self.y + self.h
    }
}

/// Emplacements de l'écran du téléphone. Les boutons de la grille de droite sont rangés en
/// pages côte à côte : la page `p` est décalée de `p × (droite.w + ESPACE)` vers la droite.
#[derive(Clone, Debug, Default)]
pub struct Disposition {
    pub portrait: bool,
    pub gauche: Zone,
    pub droite: Zone,
    pub cartes: Vec<Zone>,
    pub musique: Option<Zone>,
    pub boutons: Vec<Zone>,
    pub a_gauche: Vec<bool>,
    /// Nombre de pages de la grille de droite (on glisse horizontalement entre elles).
    pub pages: usize,
}

pub const ESPACE: f32 = 6.0;
const H_CARTE: f32 = 40.0;
const H_MUSIQUE: f32 = 74.0;

/// Calcule la mise en page pour un écran de `w`×`h` points.
/// `en_tete` : hauteur de l'horloge (+ date, voyant OBS) au-dessus des specs.
/// Les boutons qui dépassent `colonnes`×`rangees` vont d'abord dans la place libre de la
/// colonne de gauche (sous les specs ; sous le lecteur de musique, remonté, s'il est affiché),
/// puis sur les pages suivantes de la grille de droite (glisser vers la gauche).
pub fn disposition(w: f32, h: f32, en_tete: f32, nb_cartes: usize, musique: bool, nb_boutons: usize, colonnes: u32, rangees: u32) -> Disposition {
    let d = disposer(w, h, en_tete, nb_cartes, musique, nb_boutons, colonnes, rangees, 0.0);
    if d.pages > 1 {
        // Plusieurs pages : boutons un peu moins hauts pour laisser la place aux points
        disposer(w, h, en_tete, nb_cartes, musique, nb_boutons, colonnes, rangees, H_POINTS)
    } else {
        d
    }
}

/// Hauteur réservée sous la grille aux points de pagination.
pub const H_POINTS: f32 = 14.0;

#[allow(clippy::too_many_arguments)]
fn disposer(w: f32, h: f32, en_tete: f32, nb_cartes: usize, musique: bool, nb_boutons: usize, colonnes: u32, rangees: u32, reserve: f32) -> Disposition {
    let g = ESPACE;
    let portrait = h > w;
    let (gauche, droite) = if portrait {
        let gz = Zone { x: 0.0, y: 0.0, w, h: h * 0.42 };
        (gz, Zone { x: 0.0, y: gz.bas() + g, w, h: h - gz.h - g })
    } else {
        let gz = Zone { x: 0.0, y: 0.0, w: w * 0.32, h };
        (gz, Zone { x: gz.w + g, y: 0.0, w: w - gz.w - g, h })
    };
    // specs
    let cols = if portrait { 3 } else { 2 };
    let cw = (gauche.w - g * (cols as f32 - 1.0)) / cols as f32;
    let y0 = gauche.y + en_tete;
    let cartes: Vec<Zone> = (0..nb_cartes)
        .map(|i| Zone { x: gauche.x + (i % cols) as f32 * (cw + g), y: y0 + (i / cols) as f32 * (H_CARTE + 5.0), w: cw, h: H_CARTE })
        .collect();
    let fin_specs = y0 + nb_cartes.div_ceil(cols) as f32 * (H_CARTE + 5.0);

    // grille de droite
    let c = colonnes.clamp(1, 12) as usize;
    let hg = droite.h - reserve; // hauteur de la grille
    let r = if rangees == 0 { (((droite.h + g) / (112.0 + g)).floor() as usize).clamp(1, 12) } else { rangees.min(12) as usize };
    let bw = (droite.w - g * (c as f32 - 1.0)) / c as f32;
    let bh = ((hg - g * (r as f32 - 1.0)) / r as f32).max(1.0);
    let premiere = c * r;
    let debord = nb_boutons.saturating_sub(premiere);

    // place libre à gauche
    let musique_en_bas = Zone { x: gauche.x, y: (gauche.bas() - H_MUSIQUE).max(fin_specs), w: gauche.w, h: H_MUSIQUE.min(gauche.bas() - fin_specs).max(0.0) };
    let mut zone_musique = musique.then_some(musique_en_bas);
    let mut cases = Vec::new();
    if debord > 0 {
        let haut = if musique { fin_specs + H_MUSIQUE + g } else { fin_specs } + g;
        let libre = Zone { x: gauche.x, y: haut, w: gauche.w, h: gauche.bas() - haut };
        let cg = (((libre.w + g) / (bw.min(libre.w) * 0.85 + g)).floor() as usize).max(1);
        let rg = ((libre.h + g) / (bh * 0.75 + g)).floor().max(0.0) as usize;
        if rg > 0 {
            let lw = (libre.w - g * (cg as f32 - 1.0)) / cg as f32;
            let lh = ((libre.h - g * (rg as f32 - 1.0)) / rg as f32).min(bh);
            let debut = libre.bas() - (rg as f32 * (lh + g) - g); // alignées sur le bas
            for k in 0..(cg * rg).min(debord) {
                cases.push(Zone { x: libre.x + (k % cg) as f32 * (lw + g), y: debut + (k / cg) as f32 * (lh + g), w: lw, h: lh });
            }
            if musique {
                zone_musique = Some(Zone { x: gauche.x, y: fin_specs + g, w: gauche.w, h: H_MUSIQUE });
            }
        }
    }
    let ng = cases.len();
    let mut boutons = Vec::with_capacity(nb_boutons);
    let mut a_gauche = Vec::with_capacity(nb_boutons);
    let mut j = 0;
    for i in 0..nb_boutons {
        if i >= premiere && i < premiere + ng {
            boutons.push(cases[i - premiere]);
            a_gauche.push(true);
        } else {
            let (page, k) = (j / premiere, j % premiere);
            boutons.push(Zone {
                x: droite.x + page as f32 * (droite.w + g) + (k % c) as f32 * (bw + g),
                y: droite.y + (k / c) as f32 * (bh + g),
                w: bw,
                h: bh,
            });
            a_gauche.push(false);
            j += 1;
        }
    }
    let pages = j.div_ceil(premiere).max(1);
    Disposition { portrait, gauche, droite, cartes, musique: zone_musique, boutons, a_gauche, pages }
}

#[cfg(test)]
mod tests_disposition {
    use super::*;
    #[test]
    fn grille() {
        // 640×360, 4×3 : 12 boutons à droite, rien à gauche
        let d = disposition(628.0, 348.0, 62.0, 6, true, 12, 4, 3);
        assert!(d.a_gauche.iter().all(|x| !x));
        assert!(d.musique.unwrap().bas() <= 348.0 + 0.1);
        // 14 boutons sans musique : le surplus va à gauche
        let d = disposition(628.0, 348.0, 62.0, 6, false, 14, 4, 3);
        assert_eq!(d.a_gauche.iter().filter(|x| **x).count(), 2);
        // Tablette en portrait avec musique : boutons sous le lecteur
        let d = disposition(800.0, 1280.0, 62.0, 6, true, 30, 4, 3);
        let m = d.musique.unwrap();
        let g: Vec<_> = d.boutons.iter().zip(&d.a_gauche).filter(|(_, a)| **a).map(|(b, _)| *b).collect();
        assert!(!g.is_empty() && g.iter().all(|b| b.y >= m.bas()));
        // Auto : 3 rangées sur le téléphone, davantage sur une grande tablette
        let auto = |w: f32, h: f32| {
            let d = disposition(w, h, 62.0, 6, true, 100, 4, 0);
            d.boutons.iter().zip(&d.a_gauche).filter(|(b, a)| !**a && b.x < d.droite.x + d.droite.w).count() / 4
        };
        assert_eq!(auto(628.0, 348.0), 3);
        assert!(auto(1268.0, 788.0) >= 6);
        // Pas de place à gauche : pages suivantes, côte à côte
        let d = disposition(628.0, 348.0, 62.0, 6, true, 40, 4, 3);
        assert!(d.a_gauche.iter().all(|x| !x));
        assert_eq!(d.pages, 4);
        let bas = d.boutons.iter().map(|b| b.bas()).fold(0.0, f32::max);
        assert!(bas <= d.droite.bas() - H_POINTS + 0.01);
        assert_eq!(d.boutons[12].y, d.boutons[0].y);
        assert!((d.boutons[12].x - d.boutons[0].x - (d.droite.w + ESPACE)).abs() < 0.01);
    }
}
