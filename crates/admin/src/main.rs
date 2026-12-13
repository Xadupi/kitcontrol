//! KitControl — fenêtre de réglages (egui). Parle au serveur local avec le jeton d'administration.
#![cfg_attr(windows, windows_subsystem = "windows")]

use base64::Engine;
use eframe::egui::{self, Align2, Color32, FontId, Key, RichText, Rounding, Sense, TextureHandle, Vec2};
use kitcontrol_common::{
    couleur, hex, icone, join_cmd, split_cmd, titre_carte, Action, AppInfo, Config, Couleurs, Icone, ServerStatus, CARTES,
};
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ accès au serveur

fn conf_dir() -> std::path::PathBuf {
    dirs::config_dir().unwrap_or_default().join(if cfg!(windows) { "KitControl" } else { "kitcontrol" })
}

#[derive(Clone)]
struct Api {
    base: String,
    token: String,
    agent: ureq::Agent,
}

impl Api {
    fn connecter() -> Result<Self, String> {
        let port = std::fs::read_to_string(conf_dir().join("config.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Config>(&t).ok())
            .map(|c| c.serveur.port)
            .unwrap_or(8765);
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
        let base = format!("http://127.0.0.1:{port}");
        if agent.get(&base).call().is_err() {
            // Le serveur ne tourne pas : on le démarre
            let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
            let nom = if cfg!(windows) { "kitcontrol.exe" } else { "kitcontrol" };
            // (copie de secours dans mesa\ : le serveur est dans le dossier parent)
            let chemin = exe
                .into_iter()
                .flat_map(|d| [d.join(nom), d.join("..").join(nom)])
                .find(|p| p.exists()).map(|p| p.into_os_string()).unwrap_or(nom.into());
            let _ = std::process::Command::new(chemin).spawn();
            let debut = Instant::now();
            while agent.get(&base).call().is_err() {
                if debut.elapsed() > Duration::from_secs(8) {
                    return Err(format!("Le serveur KitControl ne répond pas sur le port {port}."));
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        let token = std::fs::read_to_string(conf_dir().join("token")).map_err(|e| format!("Jeton illisible : {e}"))?;
        Ok(Self { base, token: token.trim().into(), agent })
    }

    fn get<T: DeserializeOwned>(&self, chemin: &str) -> Result<T, String> {
        self.agent
            .get(&format!("{}/api/admin/{chemin}", self.base))
            .set("X-Token", &self.token)
            .call()
            .map_err(erreur)?
            .into_json()
            .map_err(|e| e.to_string())
    }

    fn envoyer<B: Serialize>(&self, methode: &str, chemin: &str, corps: &B) -> Result<serde_json::Value, String> {
        self.agent
            .request(methode, &format!("{}/api/admin/{chemin}", self.base))
            .set("X-Token", &self.token)
            .send_json(corps)
            .map_err(erreur)?
            .into_json()
            .map_err(|e| e.to_string())
    }

    fn icone_png(&self, spec: &str, px: u32) -> Option<egui::ColorImage> {
        let url = format!("{}/api/icone?v={}&t={px}", self.base, encoder(spec));
        let r = self.agent.get(&url).call().ok()?;
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut r.into_reader(), &mut buf).ok()?;
        let im = image::load_from_memory_with_format(&buf, image::ImageFormat::Png).ok()?.to_rgba8();
        Some(egui::ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], &im))
    }
}

fn erreur(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(_, r) => r
            .into_json::<serde_json::Value>()
            .ok()
            .and_then(|v| v["erreur"].as_str().map(String::from))
            .unwrap_or_else(|| "erreur du serveur".into()),
        e => e.to_string(),
    }
}

fn encoder(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn nettoyer(t: &str) -> String {
    t.chars().filter(|c| !matches!(c, '\u{FE0E}' | '\u{FE0F}' | '\u{200D}')).collect()
}

/// Émojis disponibles dans la police d'egui (donc visibles aussi sur le téléphone).
const EMOJIS: &[&str] = &[
    "🎮", "🎵", "🎧", "📷", "🎥", "📺", "💻", "🖥", "⌨", "🖱", "🖨", "💾", "📁", "📂", "📝", "📊", "📈", "🌐", "🔒", "🔓",
    "🔑", "🔔", "🔕", "🔊", "🔉", "🔇", "💡", "⚡", "🔋", "⚙", "🛠", "🚀", "⭐", "❤", "🔥", "✅", "❌", "⏯", "⏹", "⏺",
    "⏭", "⏮", "🌙", "☀", "🏠", "📱", "✉", "💬", "🗑", "🔄", "🎭", "👾", "🕹", "🐧", "🎬", "🎨", "📚", "🧩", "☕", "🍕",
];

// ------------------------------------------------------------------ application

struct Ligne {
    action: Action,
    cmd: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Boutons,
    Specs,
    Apparence,
    Telephone,
    Serveur,
}

const PAGES: [(Page, &str, &str); 5] = [
    (Page::Boutons, "▶", "Boutons"),
    (Page::Specs, "📊", "Specs"),
    (Page::Apparence, "🎨", "Apparence"),
    (Page::Telephone, "📱", "Téléphone"),
    (Page::Serveur, "🖥", "Serveur"),
];

// Palette de l'interface
const BG: Color32 = Color32::from_rgb(14, 15, 19);
const PANNEAU: Color32 = Color32::from_rgb(20, 22, 28);
const CARTE: Color32 = Color32::from_rgb(27, 30, 38);
const CARTE_HOVER: Color32 = Color32::from_rgb(36, 40, 50);
const BORD: Color32 = Color32::from_rgb(42, 46, 58);
const ACCENT: Color32 = Color32::from_rgb(99, 132, 255);
const VERT: Color32 = Color32::from_rgb(62, 207, 142);
const ROUGE: Color32 = Color32::from_rgb(255, 99, 99);
const GRIS: Color32 = Color32::from_rgb(140, 146, 160);

fn theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANNEAU;
    v.window_stroke = egui::Stroke::new(1.0_f32, BORD);
    v.window_rounding = Rounding::same(14.0);
    v.menu_rounding = Rounding::same(10.0);
    v.extreme_bg_color = Color32::from_rgb(12, 13, 17);
    v.faint_bg_color = CARTE;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    v.selection.stroke = egui::Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    let r = Rounding::same(8.0);
    for (w, fond, bord) in [
        (&mut v.widgets.noninteractive, CARTE, BORD),
        (&mut v.widgets.inactive, Color32::from_rgb(36, 40, 51), Color32::TRANSPARENT),
        (&mut v.widgets.hovered, Color32::from_rgb(46, 51, 65), BORD),
        (&mut v.widgets.active, ACCENT.gamma_multiply(0.7), ACCENT),
        (&mut v.widgets.open, Color32::from_rgb(46, 51, 65), BORD),
    ] {
        w.rounding = r;
        w.bg_fill = fond;
        w.weak_bg_fill = fond;
        w.bg_stroke = egui::Stroke::new(1.0_f32, bord);
    }
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, BORD);
    v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(200, 204, 214);
    v.widgets.inactive.fg_stroke.color = Color32::from_rgb(220, 224, 232);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(10.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 220.0;
        use egui::{FontFamily::Proportional, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::new(14.5, Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(14.5, Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(11.5, Proportional));
        s.text_styles.insert(TextStyle::Heading, FontId::new(22.0, Proportional));
    });
}

enum Fenetre {
    Aucune,
    Icone(usize),
    Appli,
    IconeAppli(usize),
}

struct Admin {
    api: Api,
    cfg: Config,
    lignes: Vec<Ligne>,
    sauve: Config,
    statut: Arc<Mutex<Option<ServerStatus>>>,
    etat_install_vu: String,
    textures: HashMap<String, Option<TextureHandle>>,
    tx_tex: Sender<(String, Option<egui::ColorImage>)>,
    rx_tex: Receiver<(String, Option<egui::ColorImage>)>,
    fenetre: Fenetre,
    apps: Arc<Mutex<Option<Vec<AppInfo>>>>,
    icones_serveur: Vec<String>,
    recherche: String,
    toast: Option<(String, bool, Instant)>,
    page: Page,
    /// Dernière modification non encore envoyée (envoi automatique après une courte pause).
    modif: Option<Instant>,
    erreur_sync: Option<String>,
    synchro: Option<Instant>,
    /// Sources d'OBS (chargées à l'ouverture du menu « Bouton OBS »).
    obs_sources: Option<Result<Vec<String>, String>>,
    polices: std::collections::BTreeSet<&'static str>,
}

impl Admin {
    fn new(cc: &eframe::CreationContext<'_>, api: Api, mut cfg: Config) -> Self {
        // Les sélecteurs de variante (U+FE0F…) n'existent pas dans les polices d'egui : sans ça,
        // les champs d'icône affichent « ⚙□ ».
        for a in &mut cfg.actions {
            a.icone = nettoyer(&a.icone);
        }
        for v in cfg.affichage.icones_cartes.values_mut() {
            *v = nettoyer(v);
        }
        let statut = Arc::new(Mutex::new(None));
        let (s, a, ctx) = (statut.clone(), api.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || loop {
            *s.lock().unwrap() = a.get::<ServerStatus>("status").ok();
            ctx.request_repaint();
            std::thread::sleep(Duration::from_millis(2500));
        });
        theme(&cc.egui_ctx);

        let (tx_tex, rx_tex) = channel();
        let mut s = Self {
            api,
            lignes: Vec::new(),
            sauve: cfg.clone(),
            cfg,
            statut,
            etat_install_vu: String::new(),
            textures: HashMap::new(),
            tx_tex,
            rx_tex,
            fenetre: Fenetre::Aucune,
            apps: Arc::new(Mutex::new(None)),
            icones_serveur: Vec::new(),
            recherche: String::new(),
            toast: None,
            page: Page::Boutons,
            modif: None,
            erreur_sync: None,
            synchro: None,
            obs_sources: None,
            polices: Default::default(),
        };
        s.charger_lignes();
        s
    }

    fn charger_lignes(&mut self) {
        self.lignes = self.cfg.actions.iter().map(|a| Ligne { action: a.clone(), cmd: join_cmd(&a.cmd) }).collect();
    }

    fn config_courante(&self) -> Config {
        let mut c = self.cfg.clone();
        c.actions = self.lignes.iter().map(|l| Action { cmd: split_cmd(&l.cmd), ..l.action.clone() }).collect();
        c
    }

    fn message(&mut self, m: impl Into<String>, err: bool) {
        self.toast = Some((m.into(), err, Instant::now()));
    }

    /// Envoie la config au serveur ; le téléphone la reprend dans la seconde.
    fn enregistrer(&mut self) {
        self.modif = None;
        let c = self.config_courante();
        if c == self.sauve {
            return;
        }
        match c.valider().and_then(|_| self.api.envoyer("PUT", "config", &c)) {
            Ok(_) => {
                self.cfg = c.clone();
                self.sauve = c;
                self.erreur_sync = None;
                self.synchro = Some(Instant::now());
            }
            Err(e) => self.erreur_sync = Some(e),
        }
    }

    fn texture(&mut self, ctx: &egui::Context, spec: &str, px: u32) -> Option<TextureHandle> {
        let cle = format!("{spec}@{px}");
        if let Some(t) = self.textures.get(&cle) {
            return t.clone();
        }
        self.textures.insert(cle.clone(), None);
        let (api, tx, ctx2, spec) = (self.api.clone(), self.tx_tex.clone(), ctx.clone(), spec.to_string());
        std::thread::spawn(move || {
            let _ = tx.send((cle, api.icone_png(&spec, px)));
            ctx2.request_repaint();
        });
        None
    }

    /// Case d'aperçu d'une icône (cliquable).
    fn apercu(&mut self, ui: &mut egui::Ui, spec: &str, taille: f32) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(taille), Sense::click());
        let fond = if resp.hovered() { CARTE_HOVER } else { Color32::from_rgb(19, 21, 27) };
        ui.painter().rect(rect, Rounding::same(10.0), fond, egui::Stroke::new(1.0_f32, if resp.hovered() { ACCENT } else { BORD }));
        match icone(spec) {
            Icone::Image(s) => {
                let px = (taille * 0.7 * ui.ctx().pixels_per_point()) as u32;
                if let Some(t) = self.texture(ui.ctx(), s, px.max(24)) {
                    let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(taille * 0.7));
                    ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
            Icone::Texte(t) => {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, nettoyer(t), FontId::proportional(taille * 0.55), Color32::WHITE);
            }
            Icone::Aucune => {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, "+", FontId::proportional(taille * 0.5), Color32::GRAY);
            }
        }
        resp
    }

    fn charger_apps(&self, ctx: &egui::Context) {
        if self.apps.lock().unwrap().is_some() {
            return;
        }
        let (api, apps, ctx) = (self.api.clone(), self.apps.clone(), ctx.clone());
        std::thread::spawn(move || {
            *apps.lock().unwrap() = Some(api.get("apps").unwrap_or_default());
            ctx.request_repaint();
        });
    }

    fn id_unique(&self, base: &str) -> String {
        let base: String = base
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let base = if base.is_empty() { "bouton".to_string() } else { base };
        let (mut id, mut n) = (base.clone(), 2);
        while self.lignes.iter().any(|l| l.action.id == id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }

    // -------------------------------------------------------------- barre du haut

    fn barre(&mut self, ui: &mut egui::Ui) {
        let st = self.statut.lock().unwrap().clone();
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("KitControl").size(20.0).strong().color(Color32::WHITE));
            ui.label(RichText::new("Réglages").size(20.0).color(GRIS));
            ui.add_space(16.0);
            // Pastille d'état du téléphone
            let (txt, c) = match st.as_ref().map(|s| &s.telephone) {
                Some(t) if t.connecte => {
                    let mut v = format!("📱 {}", t.modele.clone().unwrap_or("Téléphone".into()));
                    if let Some(b) = t.batterie {
                        v += &format!("  ·  🔋 {b} %");
                    }
                    match &t.appli {
                        Some(a) => v += &format!("  ·  v{a}"),
                        None => v += "  ·  appli absente",
                    }
                    (v, VERT)
                }
                Some(t) if t.etat == "unauthorized" => ("📱 Autorisez le débogage USB sur le téléphone".into(), Color32::from_rgb(255, 180, 70)),
                Some(_) => ("📱 Débranché — reconnexion automatique".into(), ROUGE),
                None => ("📱 …".into(), GRIS),
            };
            pastille(ui, &txt, c);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // État de la synchro (enregistrement automatique)
                let (t, c) = if let Some(e) = &self.erreur_sync {
                    (format!("⚠ {e}"), ROUGE)
                } else if self.modif.is_some() {
                    ("● Envoi…".to_string(), Color32::from_rgb(255, 180, 70))
                } else if self.synchro.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                    ("✔ Appliqué sur le téléphone".to_string(), VERT)
                } else {
                    ("✔ Synchronisé".to_string(), GRIS)
                };
                ui.label(RichText::new(t).color(c));
                ui.add_space(8.0);
                if ui.button("🔄 Relancer").on_hover_text("Reconfigure le téléphone et rouvre l'appli").clicked() {
                    let _ = self.api.envoyer("POST", "relancer", &serde_json::json!({}));
                    self.message("📱 Relance en cours…", false);
                }
                if let Some(t) = st.as_ref().map(|s| &s.telephone) {
                    let en_cours = t.installation.etat == "en cours";
                    let lib = if en_cours {
                        "⏳ Installation…".to_string()
                    } else {
                        match &t.appli {
                            None => "⬇ Installer l'appli".into(),
                            Some(v) if v != &t.version_apk => format!("⬆ Mettre à jour ({})", t.version_apk),
                            Some(_) => "Réinstaller".into(),
                        }
                    };
                    let actif = t.connecte && t.apk && !en_cours;
                    let r = ui.add_enabled(actif, egui::Button::new(lib));
                    let r = if !t.apk { r.on_disabled_hover_text("APK introuvable") } else { r };
                    if r.clicked() {
                        let _ = self.api.envoyer("POST", "installer", &serde_json::json!({}));
                    }
                    let etat = format!("{}|{}", t.installation.etat, t.installation.message);
                    if etat != self.etat_install_vu {
                        if !self.etat_install_vu.is_empty() && !en_cours && !t.installation.etat.is_empty() {
                            let err = t.installation.etat == "erreur";
                            self.message(t.installation.message.clone(), err);
                        }
                        self.etat_install_vu = etat;
                    }
                }
            });
        });
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        for (page, ico, nom) in PAGES {
            let actif = self.page == page;
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
            let fond = if actif { ACCENT.gamma_multiply(0.18) } else if resp.hovered() { CARTE } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(r, Rounding::same(10.0), fond);
            if actif {
                let barre = egui::Rect::from_min_size(r.min + Vec2::new(0.0, 10.0), Vec2::new(3.0, 20.0));
                ui.painter().rect_filled(barre, Rounding::same(2.0), ACCENT);
            }
            let c = if actif { Color32::WHITE } else { GRIS };
            ui.painter().text(r.left_center() + Vec2::new(16.0, 0.0), Align2::LEFT_CENTER, ico, FontId::proportional(16.0), c);
            ui.painter().text(r.left_center() + Vec2::new(44.0, 0.0), Align2::LEFT_CENTER, nom, FontId::proportional(15.0), c);
            if resp.clicked() {
                self.page = page;
            }
            ui.add_space(2.0);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            if let Some(st) = self.statut.lock().unwrap().as_ref() {
                ui.label(RichText::new(format!("serveur {}", st.version)).small().color(GRIS));
            }
            ui.label(RichText::new("Modifications appliquées\nen direct sur le téléphone").small().color(GRIS));
        });
    }

    /// Aperçu simplifié de l'écran du téléphone, avec la config en cours d'édition.
    fn apercu_telephone(&mut self, ui: &mut egui::Ui) {
        let c = self.config_courante();
        let a = &c.affichage;
        let col = |h: &str| {
            let [r, g, b] = couleur(h);
            Color32::from_rgb(r, g, b)
        };
        let (fond, carte, texte, sec, accent) =
            (col(&a.couleurs.fond), col(&a.couleurs.carte), col(&a.couleurs.texte), col(&a.couleurs.secondaire), col(&a.couleurs.accent));
        let paysage = c.telephone.paysage;
        let w = ui.available_width().min(260.0);
        let taille = if paysage { Vec2::new(w, w * 9.0 / 16.0) } else { Vec2::new(w * 0.62, w * 0.62 * 16.0 / 9.0) };
        ui.label(RichText::new("APERÇU").small().strong().color(GRIS));
        let (coque, _) = ui.allocate_exact_size(taille + Vec2::splat(16.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(coque, Rounding::same(18.0), Color32::from_rgb(6, 6, 8));
        p.rect_stroke(coque, Rounding::same(18.0), egui::Stroke::new(1.5_f32, BORD));
        let ecran = coque.shrink(8.0);
        p.rect_filled(ecran, Rounding::same(10.0), fond);
        let e = ecran.shrink(5.0);
        // Même calcul que le téléphone (640×360 points de référence), mis à l'échelle de l'aperçu
        let (rw, rh) = if paysage { (628.0, 348.0) } else { (348.0, 628.0) };
        let k = e.width() / rw;
        let dsp = kitcontrol_common::disposition(rw, rh, 62.0, a.cartes.len(), a.musique, c.actions.len(), a.colonnes_boutons, a.rangees_boutons);
        let rz = |z: kitcontrol_common::Zone| egui::Rect::from_min_size(e.min + Vec2::new(z.x, z.y) * k, Vec2::new(z.w, z.h) * k);
        let (g, d) = (rz(dsp.gauche), rz(dsp.droite));
        p.text(egui::pos2(g.center().x, g.min.y), Align2::CENTER_TOP, if a.format_24h { "14:32" } else { "2:32 PM" }, FontId::proportional((40.0 * k).max(9.0)), texte);
        for z in &dsp.cartes {
            let r = rz(*z);
            p.rect_filled(r, Rounding::same(3.0), carte);
            let b = egui::Rect::from_min_size(egui::pos2(r.min.x + 3.0, r.max.y - 4.0), Vec2::new((r.width() - 6.0) * 0.4, 1.5));
            p.rect_filled(b, Rounding::ZERO, accent);
        }
        if let Some(z) = dsp.musique {
            let r = rz(z);
            p.rect_filled(r, Rounding::same(3.0), carte);
            p.text(r.left_top() + Vec2::new(4.0, 3.0), Align2::LEFT_TOP, "♫", FontId::proportional(9.0), sec);
        }
        let bouton = Color32::from_rgb(carte.r().saturating_add(10), carte.g().saturating_add(10), carte.b().saturating_add(10));
        for (i, act) in c.actions.iter().enumerate() {
            let z = dsp.boutons[i];
            let (r, clip) = if dsp.a_gauche[i] { (rz(z), p.with_clip_rect(g)) } else { (rz(z), p.with_clip_rect(d)) };
            clip.rect_filled(r, Rounding::same(4.0), bouton);
            let t = (r.height() * 0.45).min(r.width() * 0.6);
            match icone(&act.icone) {
                Icone::Image(sp) => {
                    if let Some(tex) = self.texture(ui.ctx(), sp, 48) {
                        let ir = egui::Rect::from_center_size(r.center(), Vec2::splat(t));
                        clip.image(tex.id(), ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                }
                Icone::Texte(tx) => {
                    clip.text(r.center(), Align2::CENTER_CENTER, nettoyer(tx), FontId::proportional(t * 0.8), texte);
                }
                Icone::Aucune => {}
            }
        }
        if dsp.pages > 1 {
            let x0 = d.center().x - (dsp.pages as f32 - 1.0) * 4.0;
            for q in 0..dsp.pages {
                p.circle_filled(egui::pos2(x0 + q as f32 * 8.0, d.max.y - kitcontrol_common::H_POINTS * k / 2.0), 1.8, if q == 0 { texte } else { sec });
            }
            ui.label(RichText::new(format!("{} pages de boutons : glisser vers la gauche sur le téléphone", dsp.pages)).small().color(GRIS));
        }
        let _ = sec;
    }

    // -------------------------------------------------------------- sections

    fn section_boutons(&mut self, ui: &mut egui::Ui) {
        let mut action_ligne: Option<(usize, &str)> = None;
        let mut deplacement: Option<(usize, usize)> = None;
        let n = self.lignes.len();
        for i in 0..n {
            let rep = egui::Frame::none().fill(CARTE).stroke(egui::Stroke::new(1.0_f32, BORD)).rounding(12.0).inner_margin(10.0).show(ui, |ui| {
                let ligne = ui.horizontal(|ui| {
                    poignee(ui, egui::Id::new(("bouton", i)), i);
                    let spec = self.lignes[i].action.icone.clone();
                    if self.apercu(ui, &spec, 50.0).on_hover_text("Changer l'icône").clicked() {
                        self.fenetre = Fenetre::Icone(i);
                    }
                    let l = &mut self.lignes[i];
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Libellé").small().color(GRIS));
                        ui.add(egui::TextEdit::singleline(&mut l.action.label).desired_width(140.0));
                    });
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Icône").small().color(GRIS));
                        ui.add(egui::TextEdit::singleline(&mut l.action.icone).desired_width(150.0).hint_text("émoji, fichier.png, app:nom"));
                    });
                    // Boutons à droite d'abord : le champ Commande prend la place qui reste.
                    // Fenêtre étroite : il passe sur sa propre ligne, en dessous.
                    let etroit = ui.available_width() < 260.0;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("🗑").on_hover_text("Supprimer").clicked() {
                            action_ligne = Some((i, "suppr"));
                        }
                        if ui.button("▶").on_hover_text("Tester sur le PC").clicked() {
                            action_ligne = Some((i, "test"));
                        }
                        if !etroit {
                            ui.add_space(4.0);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                champ_commande(ui, &mut l.cmd);
                            });
                        }
                    });
                    etroit
                });
                if ligne.inner {
                    champ_commande(ui, &mut self.lignes[i].cmd);
                }
            });
            if let Some(de) = cible_depot(ui, &rep.response) {
                deplacement = Some((de, i));
            }
            ui.add_space(2.0);
        }
        if let Some((de, vers)) = deplacement {
            if de != vers && de < self.lignes.len() {
                let l = self.lignes.remove(de);
                self.lignes.insert(vers, l);
            }
        }
        if let Some((i, quoi)) = action_ligne {
            match quoi {
                "suppr" => {
                    self.lignes.remove(i);
                }
                "test" => {
                    let cmd = split_cmd(&self.lignes[i].cmd);
                    match self.api.envoyer("POST", "test", &serde_json::json!({ "cmd": cmd })) {
                        Ok(_) => self.message("Commande lancée", false),
                        Err(e) => self.message(e, true),
                    }
                }
                _ => {}
            }
        }
        ui.add_space(4.0);
        // Rangée qui passe à la ligne : sinon elle élargit la carte, qui glisse sous l'aperçu
        ui.horizontal_wrapped(|ui| {
            if ui.button("➕ Bouton vide").clicked() {
                let id = self.id_unique("bouton");
                self.lignes.push(Ligne { action: Action { id, label: "Nouveau".into(), icone: "⭐".into(), cmd: vec![] }, cmd: String::new() });
            }
            ui.menu_button("🎬 Bouton OBS", |ui| {
                let presets: [(&str, &str, &str); 6] = [
                    ("Enregistrer", "⏺", "@obs enregistrer"),
                    ("Pause", "⏯", "@obs pause"),
                    ("Live", "📡", "@obs diffuser"),
                    ("Replay", "💾", "@obs replay"),
                    ("Caméra virtuelle", "📷", "@obs camera-virtuelle"),
                    ("Scène", "🎬", "@obs scene 'Nom de la scène'"),
                ];
                for (lib, ico, cmd) in presets {
                    if ui.button(format!("{ico}  {lib}")).clicked() {
                        let id = self.id_unique(&format!("obs-{lib}"));
                        self.lignes.push(Ligne { action: Action { id, label: lib.into(), icone: ico.into(), cmd: split_cmd(cmd) }, cmd: cmd.into() });
                        ui.close_menu();
                    }
                }
                ui.separator();
                if self.obs_sources.is_none() {
                    self.obs_sources = Some(self.api.get::<Vec<String>>("obs-sources"));
                }
                match self.obs_sources.clone().unwrap() {
                    Ok(sources) => {
                        let mut ajout: Option<(String, String, String)> = None;
                        ui.menu_button("🔇  Couper le son d'une source", |ui| {
                            for src in &sources {
                                if ui.button(src).clicked() {
                                    ajout = Some((format!("Muet {src}"), "🔇".into(), join_cmd(&["@obs".into(), "muet".into(), src.clone()])));
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button("📷  Couper la caméra / une source", |ui| {
                            ui.label(RichText::new("Masque la source dans la scène en cours").small().color(GRIS));
                            for src in &sources {
                                if ui.button(src).clicked() {
                                    ajout = Some((format!("Cacher {src}"), "📷".into(), join_cmd(&["@obs".into(), "cacher".into(), src.clone()])));
                                    ui.close_menu();
                                }
                            }
                        });
                        if let Some((lib, ico, cmd)) = ajout {
                            let id = self.id_unique(&format!("obs-{lib}"));
                            self.lignes.push(Ligne { action: Action { id, label: lib, icone: ico, cmd: split_cmd(&cmd) }, cmd });
                        }
                    }
                    Err(e) => {
                        ui.label(RichText::new(format!("Sources indisponibles : {e}")).small().color(ROUGE));
                    }
                }
                if ui.small_button("↻ Recharger les sources").clicked() {
                    self.obs_sources = None;
                }
            });
            ui.menu_button("😺 Bouton KiTuber", |ui| {
                ui.label(RichText::new("Le bouton s'allume selon l'état de KiTuber (qui doit être lancé)").small().color(GRIS));
                let presets: [(&str, &str, &str); 10] = [
                    ("Muet", "🔇", "@kituber muet"),
                    ("Sourdine", "🔕", "@kituber sourdine"),
                    ("Suivi du visage", "👀", "@kituber suivi"),
                    ("Repos", "😐", "@kituber expression repos"),
                    ("Sourire", "😊", "@kituber expression sourire"),
                    ("Étonné", "😮", "@kituber expression etonne"),
                    ("Fâché", "😠", "@kituber expression fache"),
                    ("Triste", "😢", "@kituber expression triste"),
                    ("Concentré", "😑", "@kituber expression concentre"),
                    ("Parle", "💬", "@kituber expression parle"),
                ];
                for (lib, ico, cmd) in presets {
                    if ui.button(format!("{ico}  {lib}")).clicked() {
                        let id = self.id_unique(&format!("kituber-{lib}"));
                        self.lignes.push(Ligne { action: Action { id, label: lib.into(), icone: ico.into(), cmd: split_cmd(cmd) }, cmd: cmd.into() });
                        ui.close_menu();
                    }
                }
            });
            if ui.button("📦 Ajouter une application…").clicked() {
                self.recherche.clear();
                self.charger_apps(ui.ctx());
                self.fenetre = Fenetre::Appli;
            }
        });
        ui.add_space(6.0);
        // disposition de la grille : rangée à part (sinon elle se coupe au milieu des boutons d'ajout)
        ui.horizontal_wrapped(|ui| {
            ui.label("Colonnes");
            ui.add(egui::DragValue::new(&mut self.cfg.affichage.colonnes_boutons).range(1..=12));
            ui.label("Rangées");
            ui.add(
                egui::DragValue::new(&mut self.cfg.affichage.rangees_boutons)
                    .range(0..=12)
                    .custom_formatter(|v, _| if v == 0.0 { "Auto".into() } else { format!("{v}") }),
            )
            .on_hover_text("Rangées visibles sans défiler (Auto : selon la taille de l'écran). Les boutons en plus vont dans la place libre à gauche, puis sur d'autres pages (glisser).");
            ui.checkbox(&mut self.cfg.affichage.afficher_libelles, "Afficher les libellés");
        });
        ui.add_space(4.0);
        egui::CollapsingHeader::new(RichText::new("Commandes : comme dans un terminal, ou actions intégrées…").small().color(GRIS))
            .id_salt("aide-actions")
            .show(ui, |ui| {
                for (cmd, quoi) in [
                    ("@touche", "lecture | suivant | precedent | muet | volume+ | volume-"),
                    ("@verrouiller", "verrouille la session"),
                    ("@admin", "ouvre ces réglages"),
                    ("@obs", "enregistrer | diffuser | pause | replay | scene <nom> | muet <source> | cacher <source>"),
                    ("@kituber", "muet | sourdine | suivi | expression <nom> (repos, sourire, etonne, fache, triste, concentre, parle…)"),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(cmd).small().monospace());
                        ui.label(RichText::new(quoi).small().weak());
                    });
                }
                ui.label(RichText::new("Les boutons bascule (son/micro coupé, lecture, OBS, KiTuber) s'allument sur le téléphone quand ils sont actifs.").small().weak());
            });
    }

    fn section_specs(&mut self, ui: &mut egui::Ui) {
        let a = &mut self.cfg.affichage;
        // Ordre : actives d'abord, puis les autres
        let mut ordre: Vec<String> = a.cartes.clone();
        for (k, _) in CARTES {
            if !ordre.iter().any(|x| x == k) {
                ordre.push(k.to_string());
            }
        }
        let mut deplacement: Option<(usize, usize)> = None;
        ui.label(RichText::new("Glissez la poignée (points à gauche) pour réordonner. Les specs cochées apparaissent sur le téléphone dans cet ordre.").small().color(GRIS));
        for (i, k) in ordre.iter().enumerate() {
            let mut actif = a.cartes.contains(k);
            let rep = egui::Frame::none()
                .fill(if actif { CARTE } else { PANNEAU })
                .stroke(egui::Stroke::new(1.0_f32, BORD))
                .rounding(10.0)
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        poignee(ui, egui::Id::new(("spec", i)), i);
                        if ui.checkbox(&mut actif, "").changed() {
                            if actif {
                                a.cartes.push(k.clone());
                            } else {
                                a.cartes.retain(|x| x != k);
                            }
                        }
                        let ico = a.icones_cartes.entry(k.clone()).or_default();
                        ui.label(RichText::new(nettoyer(ico)).size(18.0));
                        ui.label(RichText::new(titre_carte(k)).size(15.0).color(if actif { Color32::WHITE } else { GRIS }));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::TextEdit::singleline(ico).desired_width(110.0).hint_text("icône"));
                        });
                    });
                });
            if let Some(de) = cible_depot(ui, &rep.response) {
                deplacement = Some((de, i));
            }
        }
        if let Some((de, vers)) = deplacement {
            if de != vers && de < ordre.len() {
                let x = ordre.remove(de);
                ordre.insert(vers, x);
                let actives: Vec<String> = ordre.into_iter().filter(|k| a.cartes.contains(k)).collect();
                a.cartes = actives;
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Rafraîchissement (ms)");
            ui.add(egui::DragValue::new(&mut a.rafraichissement_ms).range(500..=60000).speed(50));
            ui.label("Seuil orange");
            ui.add(egui::DragValue::new(&mut a.seuil_orange).range(0.0..=100.0).suffix(" %"));
            ui.label("Seuil rouge");
            ui.add(egui::DragValue::new(&mut a.seuil_rouge).range(0.0..=100.0).suffix(" %"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut a.musique, "Lecteur de musique");
            let ico = a.icones_cartes.entry("musique".into()).or_default();
            ui.add(egui::TextEdit::singleline(ico).desired_width(80.0).hint_text("icône"));
            ui.checkbox(&mut a.format_24h, "Format 24 h");
            ui.checkbox(&mut a.afficher_secondes, "Secondes");
        });
    }

    fn section_couleurs(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.cfg.affichage.couleurs;
        let champs: [(&str, &mut String); 8] = [
            ("Fond", &mut c.fond),
            ("Cartes", &mut c.carte),
            ("Texte", &mut c.texte),
            ("Texte secondaire", &mut c.secondaire),
            ("Accent", &mut c.accent),
            ("Alerte", &mut c.orange),
            ("Critique", &mut c.rouge),
            ("Texte la nuit", &mut c.nuit),
        ];
        egui::Grid::new("couleurs").num_columns(4).spacing([16.0, 6.0]).show(ui, |ui| {
            for (i, (nom, val)) in champs.into_iter().enumerate() {
                let mut rgb = couleur(val);
                ui.label(nom);
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    *val = hex(rgb);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if ui.button("Couleurs par défaut").clicked() {
            *c = Couleurs::default();
        }
    }

    fn section_telephone(&mut self, ui: &mut egui::Ui) {
        let t = &mut self.cfg.telephone;
        ui.checkbox(&mut t.paysage, "Mode paysage");
        egui::Grid::new("tel").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("Luminosité le jour");
            ui.add(egui::Slider::new(&mut t.luminosite_jour, 0..=255));
            ui.end_row();
            ui.label("Luminosité la nuit");
            ui.add(egui::Slider::new(&mut t.luminosite_nuit, 0..=255));
            ui.end_row();
            ui.label("Nuit de");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut t.nuit_debut).range(0..=23).suffix(" h"));
                ui.label("à");
                ui.add(egui::DragValue::new(&mut t.nuit_fin).range(0..=23).suffix(" h"));
            });
            ui.end_row();
        });
    }

    fn section_serveur(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.cfg.serveur;
        egui::Grid::new("srv").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("Port (redémarrage requis)");
            ui.add(egui::DragValue::new(&mut s.port).range(1024..=65535));
            ui.end_row();
            ui.label("Disque surveillé");
            ui.text_edit_singleline(&mut s.disque);
            ui.end_row();
            ui.label("Capteur température CPU");
            ui.text_edit_singleline(&mut s.capteur_temp_cpu);
            ui.end_row();
            ui.label("Capteur température GPU");
            ui.text_edit_singleline(&mut s.capteur_temp_gpu);
            ui.end_row();
        });
        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new("OBS Studio").size(15.0).strong());
        ui.checkbox(&mut s.obs, "Piloter OBS (boutons @obs, voyant REC/LIVE sur le téléphone)");
        ui.add_enabled_ui(s.obs, |ui| {
            egui::Grid::new("obs").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                ui.label("Port WebSocket");
                ui.add(egui::DragValue::new(&mut s.obs_port).range(1..=65535));
                ui.end_row();
                ui.label("Mot de passe");
                ui.add(egui::TextEdit::singleline(&mut s.obs_mot_de_passe).password(true).desired_width(220.0));
                ui.end_row();
            });
            ui.label(RichText::new("Dans OBS : Outils > Paramètres du serveur WebSocket > Activer (port et mot de passe y sont indiqués).").small().color(GRIS));
        });
        if let Some(st) = self.statut.lock().unwrap().as_ref() {
            ui.label(RichText::new(format!("Configuration : {} — serveur {}", st.config, st.version)).small().weak());
        }
    }

    // -------------------------------------------------------------- fenêtres

    fn fenetres(&mut self, ctx: &egui::Context) {
        let mut ouvert = true;
        match self.fenetre {
            Fenetre::Aucune => return,
            Fenetre::Icone(i) => {
                if self.icones_serveur.is_empty() {
                    self.icones_serveur = self.api.get("icons").unwrap_or_default();
                }
                let mut choix: Option<String> = None;
                egui::Window::new("Choisir une icône").open(&mut ouvert).default_size([560.0, 460.0]).collapsible(false).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("⬆ Importer une image…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["png", "svg", "jpg", "jpeg", "webp", "gif"]).pick_file() {
                                let nom = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                                match std::fs::read(&p) {
                                    Ok(data) => {
                                        let corps = serde_json::json!({ "nom": nom, "donnees": base64::engine::general_purpose::STANDARD.encode(data) });
                                        match self.api.envoyer("POST", "icon", &corps) {
                                            Ok(v) => {
                                                choix = v["nom"].as_str().map(String::from);
                                                self.icones_serveur.clear();
                                            }
                                            Err(e) => self.message(e, true),
                                        }
                                    }
                                    Err(e) => self.message(e.to_string(), true),
                                }
                            }
                        }
                        if ui.button("📦 Icône d'une application…").clicked() {
                            self.charger_apps(ctx);
                            self.recherche.clear();
                            self.fenetre = Fenetre::IconeAppli(i);
                        }
                    });
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.label(RichText::new("Images").weak());
                        ui.horizontal_wrapped(|ui| {
                            for n in self.icones_serveur.clone() {
                                if self.apercu(ui, &n, 52.0).on_hover_text(&n).clicked() {
                                    choix = Some(n);
                                }
                            }
                        });
                        ui.label(RichText::new("Émojis").weak());
                        ui.horizontal_wrapped(|ui| {
                            for e in EMOJIS {
                                if self.apercu(ui, e, 44.0).clicked() {
                                    choix = Some(e.to_string());
                                }
                            }
                        });
                    });
                });
                if let Some(c) = choix {
                    if let Some(l) = self.lignes.get_mut(i) {
                        l.action.icone = c;
                    }
                    ouvert = false;
                }
            }
            Fenetre::Appli | Fenetre::IconeAppli(_) => {
                let pour_icone = if let Fenetre::IconeAppli(i) = self.fenetre { Some(i) } else { None };
                let titre = if pour_icone.is_some() { "Icône d'une application" } else { "Ajouter une application" };
                let apps = self.apps.lock().unwrap().clone();
                let mut choix: Option<AppInfo> = None;
                egui::Window::new(titre).open(&mut ouvert).default_size([560.0, 480.0]).collapsible(false).show(ctx, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.recherche).hint_text("🔍 Rechercher…").desired_width(f32::INFINITY));
                    let Some(apps) = apps else {
                        ui.spinner();
                        return;
                    };
                    let q = self.recherche.to_lowercase();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for a in apps.iter().filter(|a| q.is_empty() || a.nom.to_lowercase().contains(&q) || a.id.to_lowercase().contains(&q)) {
                            ui.horizontal(|ui| {
                                let r1 = self.apercu(ui, &format!("app:{}", a.id), 34.0);
                                let r2 = ui.add(egui::Label::new(RichText::new(&a.nom).size(15.0)).sense(Sense::click()));
                                if r1.clicked() || r2.clicked() {
                                    choix = Some(a.clone());
                                }
                            });
                        }
                    });
                });
                if let Some(a) = choix {
                    let spec = format!("app:{}", a.id);
                    match pour_icone {
                        Some(i) => {
                            if let Some(l) = self.lignes.get_mut(i) {
                                l.action.icone = spec;
                            }
                        }
                        None => {
                            let id = self.id_unique(&a.nom);
                            self.lignes.push(Ligne {
                                action: Action { id, label: a.nom.clone(), icone: spec, cmd: a.cmd.clone() },
                                cmd: join_cmd(&a.cmd),
                            });
                            self.message(format!("« {} » ajouté", a.nom), false);
                        }
                    }
                    ouvert = false;
                }
            }
        }
        if !ouvert {
            self.fenetre = Fenetre::Aucune;
        }
    }
}

/// Charge les polices système des écritures présentes dans `textes` (une seule fois chacune).
pub fn assurer_polices<'a>(ctx: &egui::Context, chargees: &mut std::collections::BTreeSet<&'static str>, textes: impl IntoIterator<Item = &'a str>) {
    use kitcontrol_common::polices;
    let besoin = polices::ecritures(textes);
    if besoin.is_subset(chargees) {
        return;
    }
    chargees.extend(besoin);
    let mut fonts = egui::FontDefinitions::default();
    for e in chargees.iter() {
        let Some(f) = polices::fichier(e) else { continue };
        let Ok(data) = std::fs::read(f) else { continue };
        fonts.font_data.insert(e.to_string(), egui::FontData::from_owned(data));
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(fam).or_default().push(e.to_string());
        }
    }
    ctx.set_fonts(fonts);
}

fn section(ui: &mut egui::Ui, titre: &str, contenu: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none().fill(PANNEAU).stroke(egui::Stroke::new(1.0_f32, BORD)).rounding(14.0).inner_margin(16.0).show(ui, |ui| {
        let w = ui.available_width();
        ui.set_width(w);
        ui.set_max_width(w);
        ui.label(RichText::new(titre).size(17.0).strong().color(Color32::WHITE));
        ui.add_space(6.0);
        contenu(ui);
    });
    ui.add_space(12.0);
}

fn pastille(ui: &mut egui::Ui, txt: &str, c: Color32) {
    egui::Frame::none().fill(c.gamma_multiply(0.15)).rounding(20.0).inner_margin(egui::Margin::symmetric(12.0, 5.0)).show(ui, |ui| {
        ui.label(RichText::new(txt).color(c));
    });
}

/// Poignée de glisser-déposer (6 points) ; la charge utile est l'indice de la ligne.
fn poignee(ui: &mut egui::Ui, id: egui::Id, indice: usize) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, 36.0), Sense::hover());
    let resp = ui.interact(r, id, Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
    if resp.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), indice);
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let c = if resp.hovered() || resp.dragged() { ACCENT } else { GRIS };
    for dx in [-3.5, 3.5] {
        for dy in [-7.0, 0.0, 7.0] {
            ui.painter().circle_filled(r.center() + Vec2::new(dx, dy), 1.8, c);
        }
    }
}

/// Si une ligne est lâchée sur `cible`, renvoie son indice d'origine. Dessine le repère de dépôt.
fn cible_depot(ui: &egui::Ui, cible: &egui::Response) -> Option<usize> {
    let survol = cible.dnd_hover_payload::<usize>()?;
    ui.painter().rect_stroke(cible.rect, Rounding::same(12.0), egui::Stroke::new(2.0_f32, ACCENT));
    let _ = survol;
    cible.dnd_release_payload::<usize>().map(|d| *d)
}

impl eframe::App for Admin {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ajuster_a_l_ecran(ctx);
        {
            let textes: Vec<String> = self.lignes.iter().flat_map(|l| [l.action.label.clone(), l.cmd.clone(), l.action.icone.clone()]).collect();
            assurer_polices(ctx, &mut self.polices, textes.iter().map(String::as_str));
        }
        while let Ok((cle, img)) = self.rx_tex.try_recv() {
            let t = img.map(|i| ctx.load_texture(&cle, i, egui::TextureOptions::LINEAR));
            self.textures.insert(cle, t);
        }

        egui::TopBottomPanel::top("barre")
            .frame(egui::Frame::none().fill(PANNEAU).inner_margin(egui::Margin::symmetric(14.0, 12.0)).stroke(egui::Stroke::new(1.0_f32, BORD)))
            .show(ctx, |ui| self.barre(ui));
        egui::SidePanel::left("nav")
            .exact_width(190.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(PANNEAU).inner_margin(10.0).stroke(egui::Stroke::new(1.0_f32, BORD)))
            .show(ctx, |ui| self.navigation(ui));
        egui::SidePanel::right("apercu")
            .exact_width(300.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(BG).inner_margin(18.0))
            .show(ctx, |ui| self.apercu_telephone(ui));
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG).inner_margin(18.0)).show(ctx, |ui| {
            let titre = PAGES.iter().find(|p| p.0 == self.page).map(|p| p.2).unwrap_or("");
            ui.heading(RichText::new(titre).strong().color(Color32::WHITE));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.page {
                Page::Boutons => section(ui, "Boutons d'action", |ui| self.section_boutons(ui)),
                Page::Specs => section(ui, "Specs affichées", |ui| self.section_specs(ui)),
                Page::Apparence => section(ui, "Couleurs", |ui| self.section_couleurs(ui)),
                Page::Telephone => section(ui, "Écran et luminosité", |ui| self.section_telephone(ui)),
                Page::Serveur => section(ui, "Serveur", |ui| self.section_serveur(ui)),
            });
        });
        self.fenetres(ctx);

        // Envoi automatique : 400 ms après la dernière modification (Ctrl+S : tout de suite)
        let modifie = self.config_courante() != self.sauve;
        if modifie && self.modif.is_none() {
            self.modif = Some(Instant::now());
        }
        if !modifie {
            self.modif = None;
        }
        let maintenant = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::S));
        let glisse = egui::DragAndDrop::has_any_payload(ctx);
        if let Some(t) = self.modif {
            if maintenant || (!glisse && t.elapsed() > Duration::from_millis(400) && !ctx.input(|i| i.pointer.any_down())) {
                self.enregistrer();
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if self.synchro.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        if let Some((m, err, t)) = &self.toast {
            if t.elapsed() < Duration::from_secs(3) {
                egui::Area::new(egui::Id::new("toast")).anchor(Align2::CENTER_BOTTOM, [0.0, -24.0]).show(ctx, |ui| {
                    egui::Frame::none().fill(CARTE).stroke(egui::Stroke::new(1.0_f32, BORD)).rounding(12.0).inner_margin(egui::Margin::symmetric(16.0, 10.0)).show(ui, |ui| {
                        ui.label(RichText::new(m).color(if *err { ROUGE } else { Color32::WHITE }));
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(300));
            } else {
                self.toast = None;
            }
        }
    }
}

/// Petit écran (1024×768, 1366×768…) : la fenêtre par défaut ne tient pas, on l'agrandit
/// plutôt que de la laisser déborder.
fn ajuster_a_l_ecran(ctx: &egui::Context) {
    let id = egui::Id::new("fenetre-ajustee");
    if ctx.data(|d| d.get_temp::<bool>(id)).is_some() {
        return;
    }
    let (ecran, fenetre) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().outer_rect));
    if let (Some(ecran), Some(fenetre)) = (ecran, fenetre) {
        if fenetre.width() > ecran.x - 20.0 || fenetre.height() > ecran.y - 60.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        ctx.data_mut(|d| d.insert_temp(id, true));
    }
}

fn champ_commande(ui: &mut egui::Ui, cmd: &mut String) {
    ui.label(RichText::new("Commande").small().color(GRIS));
    ui.add(egui::TextEdit::singleline(cmd).desired_width(ui.available_width()).font(egui::TextStyle::Monospace));
}

fn options(renderer: eframe::Renderer) -> eframe::NativeOptions {
    let icone = image::load_from_memory(include_bytes!("../../../packaging/kitcontrol.png")).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("KitControl — Réglages")
        .with_app_id("kitcontrol-admin")
        .with_inner_size([1240.0, 700.0])
        .with_min_inner_size([1000.0, 560.0]);
    if let Some(i) = icone {
        viewport = viewport.with_icon(i);
    }
    eframe::NativeOptions { viewport, renderer, ..Default::default() }
}

fn lancer(renderer: eframe::Renderer) -> eframe::Result {
    let options = options(renderer);
    match Api::connecter() {
        Ok(api) => {
            let cfg = api.get::<Config>("config").unwrap_or_else(|_| Config::par_defaut());
            eframe::run_native("KitControl — Réglages", options, Box::new(move |cc| Ok(Box::new(Admin::new(cc, api, cfg)))))
        }
        Err(e) => eframe::run_simple_native("KitControl — Réglages", options, move |ctx, _| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| ui.label(RichText::new(format!("⚠ {e}")).size(16.0)));
            });
        }),
    }
}

/// Sous Windows sans pilote OpenGL 2.0 (VM, bureau à distance, pilote d'affichage de base),
/// les réglages se relancent depuis `mesa\`, où une copie de l'exe côtoie l'OpenGL logiciel
/// de Mesa (llvmpipe) : opengl32.dll est lié au démarrage, Windows le prend alors dans ce
/// dossier plutôt que dans System32.
#[cfg(windows)]
mod mesa {
    /// Relance les réglages avec Mesa ; `None` si on y est déjà ou si Mesa manque.
    pub fn relancer() -> Option<std::process::ExitStatus> {
        let exe = std::env::current_exe().ok()?;
        let dossier = exe.parent()?;
        if dossier.file_name()? == "mesa" {
            return None;
        }
        let copie = dossier.join("mesa").join(exe.file_name()?);
        if !copie.exists() {
            return None;
        }
        std::process::Command::new(copie)
            .args(std::env::args_os().skip(1))
            .env("GALLIUM_DRIVER", "llvmpipe")
            .status()
            .ok()
    }
}

fn main() -> eframe::Result {
    let r = lancer(eframe::Renderer::Glow);
    #[cfg(windows)]
    if let Err(eframe::Error::OpenGL(e)) = &r {
        eprintln!("OpenGL indisponible ({e}) : relance avec l'OpenGL logiciel (Mesa)");
        if let Some(s) = mesa::relancer() {
            std::process::exit(s.code().unwrap_or(0));
        }
    }
    r
}
