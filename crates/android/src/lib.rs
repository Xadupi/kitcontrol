//! KitControl — écran du téléphone (egui, rendu GPU natif).
//!
//! Le téléphone joint le PC sur http://127.0.0.1:8765 grâce à `adb reverse`
//! (mis en place par le serveur à chaque branchement).

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, TextureHandle, Vec2};
use kitcontrol_common::{
    couleur, debit, disposition, duree, est_nuit, Zone, ESPACE, icone, titre_carte, Icone, PublicConfig, Stats,
};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Partage {
    config: Option<PublicConfig>,
    stats: Option<Stats>,
    hors_ligne: bool,
    generation: u64,
    /// Un bouton vient d'être pressé : relire l'état tout de suite (boutons bascule allumés/éteints).
    relire: bool,
}

pub struct App {
    base: String,
    partage: Arc<Mutex<Partage>>,
    icones: HashMap<String, Option<TextureHandle>>,
    tx_icone: Sender<(String, Option<egui::ColorImage>)>,
    rx_icone: Receiver<(String, Option<egui::ColorImage>)>,
    appui: Option<(String, Instant)>,
    flash: Option<(String, Instant)>,
    generation: u64,
    /// Textures d'avant la dernière modif, affichées le temps du rechargement.
    perimees: HashMap<String, Option<TextureHandle>>,
    /// Images dont le chargement a échoué : nouvel essai après quelques secondes
    /// (avant, un échec restait mémorisé et la pochette ne revenait jamais).
    echecs: HashMap<String, Instant>,
    /// Dernière pochette affichée (adresse du morceau, texture) : gardée même si la config change.
    derniere_pochette: Option<(String, TextureHandle)>,
    /// Pagination de la grille de boutons.
    page: usize,
    glisse: f32,
    decalage: f32,
    anim_depuis: Option<(f32, f32, Instant)>,
    /// Écritures dont la police est chargée.
    polices: std::collections::BTreeSet<&'static str>,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(2)).timeout(Duration::from_secs(5)).build()
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, base: String) -> Self {
        let partage = Arc::new(Mutex::new(Partage::default()));
        let (tx_icone, rx_icone) = channel();

        // Arrière-plan : révision de la config (toutes les 0,5 s → mise à jour immédiate
        // après un enregistrement dans les réglages) et mesures du PC.
        let (p, ctx, b) = (partage.clone(), cc.egui_ctx.clone(), base.clone());
        std::thread::spawn(move || {
            let ag = agent();
            let mut rev_vue: Option<String> = None;
            let mut derniere_mesure = Instant::now() - Duration::from_secs(600);
            loop {
                let rev = ag.get(&format!("{b}/api/rev")).call().ok().and_then(|r| r.into_string().ok());
                if rev.is_some() && rev != rev_vue {
                    if let Ok(c) = ag.get(&format!("{b}/api/config")).call().and_then(|r| Ok(r.into_json::<PublicConfig>()?)) {
                        let mut g = p.lock().unwrap();
                        g.config = Some(c);
                        g.generation += 1; // icônes à recharger
                        rev_vue = rev.clone();
                        derniere_mesure = Instant::now() - Duration::from_secs(600);
                        ctx.request_repaint();
                    }
                }
                let periode = {
                    let g = p.lock().unwrap();
                    g.config.as_ref().map(|c| c.affichage.rafraichissement_ms).unwrap_or(2000).max(500)
                };
                let relire = std::mem::take(&mut p.lock().unwrap().relire);
                if relire || derniere_mesure.elapsed() >= Duration::from_millis(periode) {
                    derniere_mesure = Instant::now();
                    let r = ag.get(&format!("{b}/api/stats")).call().and_then(|r| Ok(r.into_json::<Stats>()?));
                    let mut g = p.lock().unwrap();
                    match r {
                        Ok(s) => {
                            g.stats = Some(s);
                            g.hors_ligne = false;
                        }
                        Err(_) => g.hors_ligne = true,
                    }
                    ctx.request_repaint();
                } else if rev.is_none() {
                    p.lock().unwrap().hors_ligne = true;
                    ctx.request_repaint();
                }
                // attente de 500 ms, écourtée si un bouton est pressé
                for _ in 0..10 {
                    if p.lock().unwrap().relire {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        });

        cc.egui_ctx.style_mut(|s| {
            s.interaction.selectable_labels = false;
            s.animation_time = 0.0;
        });

        Self { base, partage, icones: HashMap::new(), tx_icone, rx_icone, appui: None, flash: None, generation: 0, perimees: HashMap::new(), echecs: HashMap::new(), derniere_pochette: None, page: 0, glisse: 0.0, decalage: 0.0, anim_depuis: None, polices: Default::default() }
    }

    fn poster(&self, chemin: String) {
        let url = format!("{}{chemin}", self.base);
        let p = self.partage.clone();
        std::thread::spawn(move || {
            let _ = agent().post(&url).call();
            // laisse l'appli pilotée appliquer le changement (KiTuber : prochaine image), puis relit l'état
            std::thread::sleep(Duration::from_millis(150));
            p.lock().unwrap().relire = true;
        });
    }

    /// Texture d'une icône image (téléchargée une fois, en PNG déjà redimensionné par le serveur).
    fn texture(&mut self, ctx: &egui::Context, spec: &str, px: u32) -> Option<TextureHandle> {
        let url = format!("{}/api/icone?v={}&t={px}", self.base, encoder(spec));
        self.texture_url(ctx, format!("{spec}@{px}"), url)
    }

    /// Texture d'un PNG servi par le PC (téléchargée une fois par clé).
    fn texture_url(&mut self, ctx: &egui::Context, cle: String, url: String) -> Option<TextureHandle> {
        if let Some(t) = self.icones.get(&cle) {
            return t.clone().or_else(|| self.perimees.get(&cle).cloned().flatten());
        }
        if self.echecs.get(&cle).is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return self.perimees.get(&cle).cloned().flatten();
        }
        self.icones.insert(cle.clone(), None);
        let (tx, ctx2) = (self.tx_icone.clone(), ctx.clone());
        let ancienne = self.perimees.get(&cle).cloned().flatten();
        std::thread::spawn(move || {
            let img = agent().get(&url).call().ok().and_then(|r| {
                let mut buf = Vec::new();
                std::io::Read::read_to_end(&mut r.into_reader(), &mut buf).ok()?;
                let im = image::load_from_memory_with_format(&buf, image::ImageFormat::Png).ok()?.to_rgba8();
                Some(egui::ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], &im))
            });
            let _ = tx.send((cle, img));
            ctx2.request_repaint();
        });
        ancienne
    }
}

fn encoder(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn c32(hex: &str) -> Color32 {
    let [r, g, b] = couleur(hex);
    Color32::from_rgb(r, g, b)
}

struct Theme {
    fond: Color32,
    carte: Color32,
    texte: Color32,
    sec: Color32,
    accent: Color32,
    orange: Color32,
    rouge: Color32,
    bouton: Color32,
}

/// Heure locale (libc) : (heure, minute, seconde, jour de semaine, jour, mois)
fn maintenant() -> (u8, u8, u8, usize, u8, usize) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour as u8, tm.tm_min as u8, tm.tm_sec as u8, tm.tm_wday as usize, tm.tm_mday as u8, tm.tm_mon as usize)
    }
}

const JOURS: [&str; 7] = ["Dimanche", "Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi"];
const MOIS: [&str; 12] =
    ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Mise à l'échelle selon l'écran : la mise en page est conçue pour au moins 640×360 points
        // (paysage) / 360×640 (portrait).
        let ppp = ctx.pixels_per_point();
        let px = zone_utile(ctx).size() * ppp;
        if px.x > 0.0 && px.y > 0.0 {
            let (rw, rh) = if px.x >= px.y { (640.0, 360.0) } else { (360.0, 640.0) };
            // Petit écran : on réduit pour tout faire tenir. Grand écran (tablette) : on garde la
            // densité d'Android, ce qui laisse plus de place (rangées en plus, boutons sous la musique).
            let natif = ctx.native_pixels_per_point().unwrap_or(ppp);
            let voulu = (px.x / rw).min(px.y / rh).min(natif).clamp(0.75, 6.0);
            if (voulu - ppp).abs() > 0.01 {
                ctx.set_pixels_per_point(voulu);
            }
        }
        while let Ok((cle, img)) = self.rx_icone.try_recv() {
            match img {
                Some(i) => {
                    let tex = ctx.load_texture(&cle, i, egui::TextureOptions::LINEAR);
                    self.echecs.remove(&cle);
                    self.icones.insert(cle, Some(tex));
                }
                None => {
                    // échec : on oublie la demande pour la refaire plus tard
                    self.icones.remove(&cle);
                    self.echecs.insert(cle, Instant::now());
                }
            }
        }
        let (config, stats, hors_ligne, generation) = {
            let g = self.partage.lock().unwrap();
            (g.config.clone(), g.stats.clone(), g.hors_ligne, g.generation)
        };
        if generation != self.generation {
            // Config ou icônes modifiées : on garde les anciennes textures jusqu'au rechargement
            self.generation = generation;
            self.icones.retain(|_, t| t.is_some());
            self.perimees = std::mem::take(&mut self.icones);
        }
        let (h, m, s, wd, jour, mois) = maintenant();
        ctx.request_repaint_after(Duration::from_secs(1));

        let Some(cfg) = config else {
            egui::CentralPanel::default().frame(egui::Frame::none().fill(Color32::from_rgb(13, 15, 18))).show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label(egui::RichText::new("KitControl\nConnexion au PC…").size(22.0).color(Color32::GRAY));
                });
            });
            return;
        };
        {
            let m = stats.as_ref().map(|s| &s.media);
            let textes = cfg.actions.iter().flat_map(|x| [x.label.as_str(), x.icone.as_str()])
                .chain(m.into_iter().flat_map(|m| [m.title.as_str(), m.artist.as_str()]));
            assurer_polices(ctx, &mut self.polices, textes);
        }
        let a = &cfg.affichage;
        let co = &a.couleurs;
        let nuit = est_nuit(h, cfg.telephone.nuit_debut, cfg.telephone.nuit_fin);
        let th = Theme {
            fond: c32(&co.fond),
            carte: c32(&co.carte),
            texte: if nuit { c32(&co.nuit) } else { c32(&co.texte) },
            sec: c32(&co.secondaire),
            accent: c32(&co.accent),
            orange: c32(&co.orange),
            rouge: c32(&co.rouge),
            bouton: eclaircir(c32(&co.carte), 10),
        };

        egui::CentralPanel::default().frame(egui::Frame::none().fill(th.fond)).show(ctx, |ui| {
            let ecran = ui.max_rect().intersect(zone_utile(ctx)).shrink(6.0);
            let p = ui.painter().clone();

            // ---- zones (mise en page commune avec l'aperçu des réglages)
            let obs_actif = stats.as_ref().and_then(|s| s.obs.as_ref()).is_some_and(|o| o.enregistre || o.diffuse);
            let en_tete = 62.0 + if obs_actif { 18.0 } else { 0.0 };
            let d = disposition(ecran.width(), ecran.height(), en_tete, a.cartes.len(), a.musique, cfg.actions.len(), a.colonnes_boutons, a.rangees_boutons);
            let rz = |z: Zone| Rect::from_min_size(ecran.min + Vec2::new(z.x, z.y), Vec2::new(z.w, z.h));
            let (gauche, droite) = (rz(d.gauche), rz(d.droite));

            // ---- horloge
            let heure = match (a.format_24h, a.afficher_secondes) {
                (true, true) => format!("{h:02}:{m:02}:{s:02}"),
                (true, false) => format!("{h:02}:{m:02}"),
                (false, sec) => {
                    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
                    let ap = if h < 12 { "AM" } else { "PM" };
                    if sec { format!("{h12}:{m:02}:{s:02} {ap}") } else { format!("{h12}:{m:02} {ap}") }
                }
            };
            let mut y = gauche.min.y;
            p.text(Pos2::new(gauche.center().x, y), Align2::CENTER_TOP, heure, FontId::proportional(40.0), th.texte);
            y += 42.0;
            p.text(
                Pos2::new(gauche.center().x, y),
                Align2::CENTER_TOP,
                format!("{} {jour} {}", JOURS[wd % 7], MOIS[mois % 12]),
                FontId::proportional(12.0),
                th.sec,
            );
            y += 20.0;
            if let Some(o) = stats.as_ref().and_then(|s| s.obs.as_ref()).filter(|o| o.enregistre || o.diffuse) {
                let mut t = Vec::new();
                if o.diffuse {
                    t.push("● LIVE".to_string());
                }
                if o.enregistre {
                    t.push(if o.pause { format!("⏸ REC {}", o.duree) } else { format!("● REC {}", o.duree) });
                }
                p.text(Pos2::new(gauche.center().x, y), Align2::CENTER_TOP, t.join("   "), FontId::proportional(12.0), th.rouge);
            }

            // ---- specs
            for (cle, z) in a.cartes.iter().zip(&d.cartes) {
                self.spec(ui, &p, &th, a, cle, rz(*z), stats.as_ref());
            }

            // ---- musique
            if let Some(z) = d.musique {
                if z.h > 20.0 {
                    self.musique(ui, &p, &th, a, rz(z), stats.as_ref());
                }
            }

            // ---- boutons : à gauche (place libre) puis grille de droite en pages
            for (i, act) in cfg.actions.iter().enumerate() {
                if d.a_gauche[i] {
                    self.bouton(ui, ctx, &th, a, act, rz(d.boutons[i]), stats.as_ref());
                }
            }
            // Grille de droite en pages : on glisse horizontalement pour changer de page.
            let pas = d.droite.w + ESPACE;
            self.page = self.page.min(d.pages - 1);
            let fond = ui.interact(droite, ui.id().with("pages"), Sense::drag());
            if fond.dragged() {
                self.glisse += fond.drag_delta().x;
            }
            if fond.drag_stopped() {
                let seuil = (pas * 0.18).min(80.0);
                if self.glisse < -seuil && self.page + 1 < d.pages {
                    self.page += 1;
                } else if self.glisse > seuil && self.page > 0 {
                    self.page -= 1;
                }
                // l'animation repart de la position du doigt
                let depart = -(self.page as f32 * pas);
                self.anim_depuis = Some((self.decalage, depart, Instant::now()));
                self.glisse = 0.0;
            }
            let cible = -(self.page as f32 * pas);
            self.decalage = if fond.dragged() {
                // résistance aux bords
                let brut = cible + self.glisse;
                brut.clamp(-((d.pages - 1) as f32 * pas) - pas * 0.25, pas * 0.25)
            } else if let Some((de, vers, t)) = self.anim_depuis {
                let x = (t.elapsed().as_secs_f32() / 0.22).min(1.0);
                let e = 1.0 - (1.0 - x).powi(3);
                if x >= 1.0 {
                    self.anim_depuis = None;
                } else {
                    ctx.request_repaint();
                }
                de + (vers - de) * e
            } else {
                cible
            };
            let decalage = self.decalage;
            let mut ui_droite = ui.new_child(egui::UiBuilder::new().max_rect(droite));
            ui_droite.set_clip_rect(droite.expand(2.0));
            for (i, act) in cfg.actions.iter().enumerate() {
                if d.a_gauche[i] {
                    continue;
                }
                let r = rz(d.boutons[i]).translate(Vec2::new(decalage, 0.0));
                if r.max.x < droite.min.x || r.min.x > droite.max.x {
                    continue;
                }
                self.bouton(&mut ui_droite, ctx, &th, a, act, r, stats.as_ref());
            }
            // Points de pagination
            if d.pages > 1 {
                let y = droite.max.y - kitcontrol_common::H_POINTS / 2.0 + 1.0;
                let x0 = droite.center().x - (d.pages as f32 - 1.0) * 7.0;
                for k in 0..d.pages {
                    let c = if k == self.page { th.texte } else { th.sec.gamma_multiply(0.5) };
                    p.circle_filled(Pos2::new(x0 + k as f32 * 14.0, y), 3.0, c);
                }
            }

            if hors_ligne {
                p.rect_filled(ui.max_rect(), Rounding::ZERO, Color32::from_black_alpha(220));
                p.text(ui.max_rect().center(), Align2::CENTER_CENTER, "PC injoignable…", FontId::proportional(20.0), th.rouge);
            }
        });
    }
}

/// Retire les sélecteurs de variante / liants d'émojis que la police ne connaît pas.
fn nettoyer(t: &str) -> String {
    t.chars().filter(|c| !matches!(c, '\u{FE0E}' | '\u{FE0F}' | '\u{200D}')).collect()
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

/// Texte sur une ligne de `largeur` points ; s'il est trop long, il défile en boucle
/// (pause de 2 s au début, puis 25 points/s).
fn defiler(ctx: &egui::Context, p: &egui::Painter, pos: Pos2, largeur: f32, texte: &str, police: FontId, c: Color32, centre: bool) {
    let g = p.layout_no_wrap(texte.to_string(), police, c);
    let h = g.size().y;
    if g.size().x <= largeur {
        let x = if centre { pos.x + (largeur - g.size().x) / 2.0 } else { pos.x };
        p.galley(Pos2::new(x, pos.y), g, c);
        return;
    }
    let ecart = 30.0;
    let tour = g.size().x + ecart;
    let (pause, vitesse) = (2.0, 25.0);
    let duree = pause + tour / vitesse;
    let t = (ctx.input(|i| i.time) % duree as f64) as f32;
    let dx = ((t - pause).max(0.0) * vitesse).min(tour);
    let zone = Rect::from_min_size(pos, Vec2::new(largeur, h));
    let pc = p.with_clip_rect(zone.intersect(p.clip_rect()));
    pc.galley(Pos2::new(pos.x - dx, pos.y), g.clone(), c);
    pc.galley(Pos2::new(pos.x - dx + tour, pos.y), g, c);
    ctx.request_repaint_after(Duration::from_millis(40));
}

fn eclaircir(c: Color32, n: u8) -> Color32 {
    Color32::from_rgb(c.r().saturating_add(n), c.g().saturating_add(n), c.b().saturating_add(n))
}

impl App {
    #[allow(clippy::too_many_arguments)]
    fn bouton(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, th: &Theme, a: &kitcontrol_common::Affichage, act: &kitcontrol_common::PublicAction, r: Rect, stats: Option<&Stats>) {
            let resp = ui.interact(r, ui.id().with(&act.id), Sense::click());
            if resp.is_pointer_button_down_on() && self.appui.as_ref().map(|x| &x.0) != Some(&act.id) {
                self.appui = Some((act.id.clone(), Instant::now()));
            }
            if resp.clicked() {
                self.poster(format!("/api/action/{}", act.id));
                self.flash = Some((act.id.clone(), Instant::now()));
            }
            let appuye = resp.is_pointer_button_down_on();
            let flash = self.flash.as_ref().is_some_and(|(id, t)| id == &act.id && t.elapsed() < Duration::from_millis(350));
            if flash {
                ctx.request_repaint_after(Duration::from_millis(360));
            }
            // Bouton OBS allumé quand l'état correspondant est actif
            let actif_obs = stats.and_then(|s| s.obs.as_ref()).is_some_and(|o| {
                let (c, arg) = act.obs.split_once(' ').unwrap_or((act.obs.as_str(), ""));
                match c {
                    "enregistrer" => o.enregistre,
                    "diffuser" => o.diffuse,
                    "pause" => o.pause,
                    "scene" => !arg.is_empty() && o.scene == arg,
                    "muet" => o.muets.iter().any(|x| x == arg),
                    "cacher" => o.caches.iter().any(|x| x == arg),
                    _ => false,
                }
            });
            // Bouton KiTuber allumé quand son état est actif (muet, sourdine, suivi, expression forcée)
            let actif_kit = stats.and_then(|s| s.kituber.as_ref()).is_some_and(|k| {
                let (c, arg) = act.kituber.split_once(' ').unwrap_or((act.kituber.as_str(), ""));
                match c {
                    "muet" => k.muet,
                    "sourdine" => k.sourdine,
                    "suivi" => k.suivi,
                    "expression" => !arg.is_empty() && k.expression == arg,
                    _ => false,
                }
            });
            let actif_bascule = stats.is_some_and(|s| s.actifs.iter().any(|x| x == &act.id));
            let fond = if appuye {
                th.accent
            } else if flash {
                Color32::from_rgb(46, 125, 79)
            } else if actif_kit || actif_bascule {
                th.accent.gamma_multiply(0.55)
            } else if actif_obs {
                th.rouge.gamma_multiply(0.55)
            } else {
                th.bouton
            };
            let pp = ui.painter();
            pp.rect_filled(r, Rounding::same(12.0), fond);
            if actif_obs {
                pp.rect_stroke(r, Rounding::same(12.0), egui::Stroke::new(2.0_f32, th.rouge));
            }
            let avec_lib = a.afficher_libelles && !act.label.is_empty();
            let taille_ico = (r.height() * if avec_lib { 0.42 } else { 0.55 }).min(r.width() * 0.6);
            let centre_ico = Pos2::new(r.center().x, r.center().y - if avec_lib { 10.0 } else { 0.0 });
            match icone(&act.icone) {
                Icone::Image(spec) => {
                    let px = (taille_ico * ctx.pixels_per_point()).round() as u32;
                    if let Some(t) = self.texture(ctx, spec, px.clamp(32, 192)) {
                        let ir = Rect::from_center_size(centre_ico, Vec2::splat(taille_ico));
                        pp.image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                }
                Icone::Texte(t) => {
        let t = nettoyer(t);
                    pp.text(centre_ico, Align2::CENTER_CENTER, t, FontId::proportional(taille_ico * 0.85), th.texte);
                }
                Icone::Aucune => {}
            }
            if avec_lib {
                // Libellé centré ; s'il est trop long, il défile
                let largeur = r.width() - 12.0;
                let pp = pp.with_clip_rect(r.intersect(pp.clip_rect()));
                defiler(ctx, &pp, Pos2::new(r.min.x + 6.0, r.max.y - 22.0), largeur, &act.label, FontId::proportional(13.0), th.sec, true);
            }
    }

    #[allow(clippy::too_many_arguments)]
    fn spec(&mut self, ui: &egui::Ui, p: &egui::Painter, th: &Theme, a: &kitcontrol_common::Affichage, cle: &str, r: Rect, s: Option<&Stats>) {
        p.rect_filled(r, Rounding::same(8.0), th.carte);
        let (val, detail, pct, inverse): (String, String, Option<f32>, bool) = match s {
            None => ("–".into(), String::new(), None, false),
            Some(s) => match cle {
                "cpu" => (format!("{:.0}%", s.cpu), s.cpu_temp.map(|t| format!("{t:.0}°")).unwrap_or_default(), Some(s.cpu), false),
                "ram" => (format!("{:.0}%", s.ram), format!("{}G", s.ram_used), Some(s.ram), false),
                "disque" => (format!("{:.0}%", s.disk), format!("{:.0}G", s.disk_free), Some(s.disk), false),
                "batterie" => match s.battery {
                    Some(b) => (format!("{b:.0}%"), if s.plugged == Some(true) { "⚡".into() } else { String::new() }, Some(b), true),
                    None => ("—".into(), String::new(), None, false),
                },
                "reseau" => (format!("⬇{}", debit(s.down)), format!("⬆{}", debit(s.up)), None, false),
                "gpu" => (s.gpu_temp.map(|t| format!("{t:.0}°C")).unwrap_or("—".into()), String::new(), None, false),
                "uptime" => (duree(s.uptime), String::new(), None, false),
                _ => ("?".into(), String::new(), None, false),
            },
        };
        // titre + icône
        let mut x = r.min.x + 7.0;
        let ico = a.icones_cartes.get(cle).map(String::as_str).unwrap_or("");
        match icone(ico) {
            Icone::Texte(t) => {
                let t = nettoyer(t);
                p.text(Pos2::new(x, r.min.y + 4.0), Align2::LEFT_TOP, t, FontId::proportional(10.0), th.sec);
                x += 14.0;
            }
            Icone::Image(spec) => {
                let px = (12.0 * ui.ctx().pixels_per_point()) as u32;
                if let Some(t) = self.texture(ui.ctx(), spec, px.max(24)) {
                    p.image(t.id(), Rect::from_min_size(Pos2::new(x, r.min.y + 4.0), Vec2::splat(11.0)),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                x += 14.0;
            }
            Icone::Aucune => {}
        }
        p.text(Pos2::new(x, r.min.y + 4.0), Align2::LEFT_TOP, titre_carte(cle).to_uppercase(), FontId::proportional(9.0), th.sec);
        let g = p.layout_no_wrap(val, FontId::proportional(15.0), th.texte);
        let w = g.size().x;
        p.galley(Pos2::new(r.min.x + 7.0, r.min.y + 16.0), g, th.texte);
        if !detail.is_empty() {
            p.text(Pos2::new(r.min.x + 10.0 + w, r.min.y + 20.0), Align2::LEFT_TOP, detail, FontId::proportional(10.0), th.sec);
        }
        if let Some(pct) = pct {
            let barre = Rect::from_min_size(Pos2::new(r.min.x + 7.0, r.max.y - 6.0), Vec2::new(r.width() - 14.0, 3.0));
            p.rect_filled(barre, Rounding::same(1.5), Color32::from_white_alpha(20));
            let niveau = if inverse { 100.0 - pct } else { pct };
            let c = if niveau > a.seuil_rouge { th.rouge } else if niveau > a.seuil_orange { th.orange } else { th.accent };
            let mut plein = barre;
            plein.set_width(barre.width() * (pct / 100.0).clamp(0.0, 1.0));
            p.rect_filled(plein, Rounding::same(1.5), c);
        }
    }

    fn musique(&mut self, ui: &mut egui::Ui, p: &egui::Painter, th: &Theme, a: &kitcontrol_common::Affichage, r: Rect, s: Option<&Stats>) {
        p.rect_filled(r, Rounding::same(8.0), th.carte);
        let m = s.map(|s| s.media.clone()).unwrap_or_default();
        let titre = if m.status.is_empty() { "Aucun lecteur".to_string() } else if m.title.is_empty() { "Sans titre".into() } else { m.title };
        let ico = a.icones_cartes.get("musique").cloned().unwrap_or_default();
        let mut x = r.min.x + 8.0;
        // Pochette à gauche, sur toute la hauteur de la carte
        let mut pochette = false;
        if !m.art.is_empty() {
            let cote = r.height() - 10.0;
            let px = ((cote * ui.ctx().pixels_per_point()).round() as u32).clamp(32, 512);
            let url = format!("{}/api/pochette?t={px}&v={}", self.base, encoder(&m.art));
            let tex = self.texture_url(ui.ctx(), format!("pochette:{}@{px}", m.art), url);
            if let Some(t) = &tex {
                self.derniere_pochette = Some((m.art.clone(), t.clone()));
            }
            // Pendant un rechargement (ou un échec passager), on garde la pochette de ce morceau
            let tex = tex.or_else(|| self.derniere_pochette.as_ref().filter(|(a, _)| *a == m.art).map(|(_, t)| t.clone()));
            if let Some(t) = tex {
                let ir = Rect::from_min_size(Pos2::new(r.min.x + 5.0, r.min.y + 5.0), Vec2::splat(cote));
                let mut forme = egui::epaint::RectShape::filled(ir, Rounding::same(6.0), Color32::WHITE);
                forme.fill_texture_id = t.id();
                forme.uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                p.add(forme);
                pochette = true;
            }
        }
        let r = if pochette { Rect::from_min_max(Pos2::new(r.min.x + r.height() - 2.0, r.min.y), r.max) } else { r };
        if pochette {
            x = r.min.x + 8.0;
        } else if let Icone::Texte(t) = icone(&ico) {
            let t = nettoyer(t);
            p.text(Pos2::new(x, r.min.y + 7.0), Align2::LEFT_TOP, t, FontId::proportional(13.0), th.sec);
            x += 18.0;
        }
        let largeur = r.max.x - x - 6.0;
        defiler(ui.ctx(), p, Pos2::new(x, r.min.y + 6.0), largeur, &titre, FontId::proportional(12.0), th.texte, false);
        if !m.artist.is_empty() {
            defiler(ui.ctx(), p, Pos2::new(x, r.min.y + 21.0), largeur, &m.artist, FontId::proportional(10.0), th.sec, false);
        }
        let boutons = [("⏮", "previous"), (if m.status == "Playing" { "⏸" } else { "▶" }, "play-pause"), ("⏭", "next")];
        let d = 30.0;
        for (i, (sym, act)) in boutons.iter().enumerate() {
            let cx = r.min.x + r.width() * (i as f32 * 2.0 + 1.0) / 6.0;
            let c = Pos2::new(cx, r.max.y - d / 2.0 - 6.0);
            let zone = Rect::from_center_size(c, Vec2::splat(d + 8.0));
            let resp = ui.interact(zone, ui.id().with(("media", i)), Sense::click());
            let fond = if resp.is_pointer_button_down_on() { th.accent } else { Color32::from_white_alpha(14) };
            p.circle_filled(c, d / 2.0, fond);
            p.text(c, Align2::CENTER_CENTER, *sym, FontId::proportional(14.0), th.texte);
            if resp.clicked() {
                self.poster(format!("/api/media/{act}"));
            }
        }
    }
}

// ------------------------------------------------------------------ Android

#[cfg(target_os = "android")]
static ACTIVITE: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

/// Partie de l'écran réellement visible, en points : sans la barre de navigation Android
/// (boutons à l'écran), que la surface de dessin recouvre pourtant.
fn zone_utile(ctx: &egui::Context) -> Rect {
    let tout = ctx.screen_rect();
    #[cfg(target_os = "android")]
    if let Some(app) = ACTIVITE.get() {
        let r = app.content_rect();
        if r.right > r.left && r.bottom > r.top {
            let ppp = ctx.pixels_per_point();
            let z = Rect::from_min_max(
                egui::pos2(r.left as f32 / ppp, r.top as f32 / ppp),
                egui::pos2(r.right as f32 / ppp, r.bottom as f32 / ppp),
            );
            let z = tout.intersect(z);
            if z.width() > 0.0 && z.height() > 0.0 {
                return z;
            }
        }
    }
    tout
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::activity::WindowManagerFlags;
    use winit::platform::android::EventLoopBuilderExtAndroid;

    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info));
    let _ = ACTIVITE.set(app.clone());
    app.set_window_flags(
        WindowManagerFlags::KEEP_SCREEN_ON | WindowManagerFlags::FULLSCREEN | WindowManagerFlags::SHOW_WHEN_LOCKED
            | WindowManagerFlags::DISMISS_KEYGUARD | WindowManagerFlags::TURN_SCREEN_ON,
        WindowManagerFlags::empty(),
    );
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |b| {
            b.with_android_app(app);
        })),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let base = format!("http://127.0.0.1:{}", kitcontrol_common::PHONE_PORT);
    if let Err(e) = eframe::run_native("KitControl", options, Box::new(move |cc| Ok(Box::new(App::new(cc, base))))) {
        log::error!("KitControl : {e}");
    }
}
