//! Mesures du PC (sysinfo) + batterie + musique.

use crate::proc;
use kitcontrol_common::{Config, Media, Stats};
use std::time::{Duration, Instant};
use sysinfo::{Components, Disks, Networks, System};

pub struct Collecteur {
    sys: System,
    nets: Networks,
    comps: Components,
    disks: Disks,
    dernier: Instant,
    dernier_disque: Instant,
}

impl Collecteur {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        Self {
            sys,
            nets: Networks::new_with_refreshed_list(),
            comps: Components::new_with_refreshed_list(),
            disks: Disks::new_with_refreshed_list(),
            dernier: Instant::now(),
            dernier_disque: Instant::now(),
        }
    }

    pub fn mesurer(&mut self, cfg: &Config) -> Stats {
        let dt = self.dernier.elapsed().as_secs_f64().max(0.1);
        self.dernier = Instant::now();
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.nets.refresh();
        self.comps.refresh();
        if self.dernier_disque.elapsed() > Duration::from_secs(30) {
            self.disks.refresh_list();
            self.dernier_disque = Instant::now();
        } else {
            self.disks.refresh();
        }

        let (down, up) = self
            .nets
            .iter()
            .filter(|(nom, _)| !nom.starts_with("lo"))
            .fold((0u64, 0u64), |(d, u), (_, n)| (d + n.received(), u + n.transmitted()));

        let total = self.sys.total_memory() as f32;
        let used = self.sys.used_memory() as f32;
        let gib = 1024.0 * 1024.0 * 1024.0;

        // Disque : point de montage le plus long qui contient le chemin demandé
        let voulu = if cfg.serveur.disque.is_empty() {
            if cfg!(windows) { "C:\\".to_string() } else { "/".to_string() }
        } else {
            cfg.serveur.disque.clone()
        };
        let disk = self
            .disks
            .iter()
            .filter(|d| voulu.starts_with(&*d.mount_point().to_string_lossy()))
            .max_by_key(|d| d.mount_point().as_os_str().len());
        let (disk_pct, disk_free) = disk
            .map(|d| {
                let t = d.total_space().max(1) as f32;
                let a = d.available_space() as f32;
                ((t - a) / t * 100.0, a / gib)
            })
            .unwrap_or((0.0, 0.0));

        let (battery, plugged) = batterie();

        Stats {
            cpu: self.sys.global_cpu_usage(),
            cpu_temp: self.temperature(&cfg.serveur.capteur_temp_cpu),
            gpu_temp: self.temperature(&cfg.serveur.capteur_temp_gpu),
            ram: if total > 0.0 { used / total * 100.0 } else { 0.0 },
            ram_used: (used / gib * 10.0).round() / 10.0,
            ram_total: (total / gib * 10.0).round() / 10.0,
            disk: disk_pct,
            disk_free: disk_free.round(),
            down: down as f64 / dt,
            up: up as f64 / dt,
            battery,
            plugged,
            uptime: System::uptime(),
            media: if cfg.affichage.musique { musique() } else { Media::default() },
            actifs: actifs(cfg),
            obs: crate::obs::etat(),
            kituber: if cfg.actions.iter().any(|a| a.cmd.first().map(String::as_str) == Some("@kituber")) {
                crate::kituber::etat()
            } else {
                None
            },
        }
    }

    /// Température du premier capteur dont le nom contient `nom` (ex. « k10temp », « amdgpu »).
    fn temperature(&self, nom: &str) -> Option<f32> {
        if nom.is_empty() {
            return None;
        }
        let nom = nom.to_lowercase();
        self.comps
            .iter()
            .find(|c| c.label().to_lowercase().contains(&nom))
            .map(|c| c.temperature().round())
            .filter(|t| t.is_finite() && *t > 0.0)
    }
}

#[cfg(target_os = "linux")]
fn batterie() -> (Option<f32>, Option<bool>) {
    use std::fs;
    let (mut pct, mut secteur) = (None, None);
    if let Ok(dir) = fs::read_dir("/sys/class/power_supply") {
        for e in dir.flatten() {
            let p = e.path();
            let lire = |f: &str| fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
            match lire("type").as_str() {
                "Battery" if pct.is_none() => pct = lire("capacity").parse().ok(),
                "Mains" => secteur = Some(secteur.unwrap_or(false) || lire("online") == "1"),
                _ => {}
            }
        }
    }
    (pct, if pct.is_some() { secteur.or(Some(false)) } else { None })
}

#[cfg(windows)]
fn batterie() -> (Option<f32>, Option<bool>) {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return (None, None);
    }
    (Some(s.BatteryLifePercent as f32), Some(s.ACLineStatus == 1))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn batterie() -> (Option<f32>, Option<bool>) {
    (None, None)
}

/// Lecteur affiché sur le téléphone : c'est lui que pilotent ⏮ ⏯ ⏭.
static LECTEUR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

#[cfg_attr(windows, allow(dead_code))]
pub fn lecteur_courant() -> String {
    LECTEUR.lock().unwrap().clone()
}

static POCHETTE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Adresse de la pochette du dernier morceau mesuré.
pub fn pochette_courante() -> String {
    POCHETTE.lock().unwrap().clone()
}

fn musique() -> Media {
    let m = musique_brut();
    *POCHETTE.lock().unwrap() = m.art.clone();
    m
}

fn musique_brut() -> Media {
    if cfg!(windows) {
        return Media::default();
    }
    // Un seul appel à playerctl, pour tous les lecteurs ; on garde celui qui joue
    let out = proc::run(
        &["playerctl", "-a", "metadata", "--format", "{{status}}\t{{playerName}}\t{{title}}\t{{artist}}\t{{mpris:artUrl}}"],
        Duration::from_secs(2),
    );
    if !out.ok {
        return Media::default();
    }
    let lignes: Vec<&str> = out.stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    // Un même morceau peut avoir deux lecteurs (ex. firefox sans pochette + plasma-browser-integration
    // avec) : on préfère celui qui joue ET a une pochette, puis celui qui joue, puis le premier.
    let a_pochette = |l: &&&str| l.rsplit('\t').next().is_some_and(|a| !a.trim().is_empty());
    let ligne = lignes
        .iter()
        .filter(|l| l.starts_with("Playing"))
        .find(a_pochette)
        .or_else(|| lignes.iter().find(|l| l.starts_with("Playing")))
        .or(lignes.first())
        .copied()
        .unwrap_or("");
    let mut it = ligne.splitn(5, '\t');
    let status = it.next().unwrap_or("").to_string();
    *LECTEUR.lock().unwrap() = it.next().unwrap_or("").to_string();
    Media {
        status,
        title: it.next().unwrap_or("").to_string(),
        artist: it.next().unwrap_or("").to_string(),
        art: it.next().unwrap_or("").trim().to_string(),
    }
}


/// Boutons bascule allumés : ceux dont la commande coupe/rétablit un son (état lu dans PipeWire)
/// ou lance/met en pause la lecture.
fn actifs(cfg: &Config) -> Vec<String> {
    let mut muets: std::collections::HashMap<String, bool> = Default::default();
    let mut lecture: Option<bool> = None;
    let mut out = Vec::new();
    for a in &cfg.actions {
        let c: Vec<&str> = a.cmd.iter().map(String::as_str).collect();
        let actif = match c.as_slice() {
            ["wpctl", "set-mute", cible, "toggle"] => Some(muet(&mut muets, cible)),
            ["@touche", "muet"] => Some(muet(&mut muets, "@DEFAULT_AUDIO_SINK@")),
            ["@touche", "lecture"] => Some(*lecture.get_or_insert_with(en_lecture)),
            _ => None,
        };
        if actif == Some(true) {
            out.push(a.id.clone());
        }
    }
    out
}

#[cfg(not(windows))]
fn muet(cache: &mut std::collections::HashMap<String, bool>, cible: &str) -> bool {
    *cache.entry(cible.to_string()).or_insert_with(|| {
        crate::proc::run(&["wpctl", "get-volume", cible], Duration::from_secs(2)).stdout.contains("[MUTED]")
    })
}

#[cfg(windows)]
fn muet(_: &mut std::collections::HashMap<String, bool>, _: &str) -> bool {
    false
}

#[cfg(not(windows))]
fn en_lecture() -> bool {
    let l = lecteur_courant();
    let mut args = vec!["playerctl"];
    if !l.is_empty() {
        args.extend(["-p", l.as_str()]);
    }
    args.push("status");
    crate::proc::run(&args, Duration::from_secs(2)).stdout.trim() == "Playing"
}

#[cfg(windows)]
fn en_lecture() -> bool {
    false
}
