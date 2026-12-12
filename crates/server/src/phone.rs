//! Pilotage du téléphone par adb : configuration, installation de l'appli, luminosité.

use crate::{conf, proc};
use kitcontrol_common::{est_nuit, Installation, PhoneStatus, ANDROID_PACKAGE, PHONE_PORT, VERSION};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

static INSTALL: Mutex<Installation> = Mutex::new(Installation { etat: String::new(), message: String::new() });

fn adb_path() -> String {
    let nom = if cfg!(windows) { "platform-tools/adb.exe" } else { "platform-tools/adb" };
    conf::find_data(nom).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "adb".into())
}

pub fn adb(args: &[&str], timeout_s: u64) -> proc::Output {
    let a = adb_path();
    let mut v = vec![a.as_str()];
    v.extend_from_slice(args);
    proc::run(&v, Duration::from_secs(timeout_s))
}

/// Démarre le serveur adb une fois, en réessayant si un autre programme le démarre au même moment.
pub fn demarrer_adb() {
    for essai in 0..5 {
        if adb(&["start-server"], 15).ok {
            return;
        }
        eprintln!("adb start-server a échoué (essai {}), nouvel essai", essai + 1);
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn shell(cmd: &str) -> proc::Output {
    adb(&["shell", cmd], 10)
}

pub fn apk() -> Option<PathBuf> {
    conf::find_data("kitcontrol.apk").or_else(|| conf::find_data("target/kitcontrol.apk"))
}

pub fn connecte() -> bool {
    adb(&["get-state"], 3).stdout.trim() == "device"
}

pub fn version_appli() -> Option<String> {
    let out = shell(&format!("dumpsys package {ANDROID_PACKAGE} | grep versionName")).stdout;
    out.split("versionName=").nth(1).map(|s| s.split_whitespace().next().unwrap_or("").to_string())
}

/// Configure le téléphone branché et y ouvre KitControl.
pub fn configurer() {
    let cfg = conf::load();
    adb(&["reverse", &format!("tcp:{PHONE_PORT}"), &format!("tcp:{}", cfg.serveur.port)], 10);
    for cmd in [
        "svc power stayon true".to_string(), // pas de mise en veille
        "settings put system screen_off_timeout 2147483647".into(),
        "settings put system accelerometer_rotation 0".into(), // orientation fixe
        format!("settings put system user_rotation {}", cfg.telephone.paysage as u8),
        "settings put system screen_brightness_mode 0".into(), // luminosité gérée ici
        "settings put global window_animation_scale 0".into(), // moins de lag
        "settings put global transition_animation_scale 0".into(),
        "settings put global animator_duration_scale 0".into(),
        "am force-stop com.android.chrome".into(), // libère de la RAM
        "input keyevent KEYCODE_WAKEUP".into(),
    ] {
        shell(&cmd);
    }
    shell(&format!("am start -n {ANDROID_PACKAGE}/android.app.NativeActivity"));
}

/// Installe (ou met à jour) l'appli Android sur le téléphone branché.
pub fn installer() -> bool {
    let fin = |etat: &str, msg: String| {
        *INSTALL.lock().unwrap() = Installation { etat: etat.into(), message: msg };
    };
    fin("en cours", "Installation sur le téléphone…".into());
    let Some(apk) = apk() else {
        fin("erreur", "APK introuvable".into());
        return false;
    };
    if !connecte() {
        fin("erreur", "Aucun téléphone autorisé n'est branché".into());
        return false;
    }
    let out = adb(&["install", "-r", &apk.to_string_lossy()], 180);
    if !out.stdout.contains("Success") {
        let msg = format!("{}{}", out.stdout, out.stderr);
        let msg = msg.trim();
        fin("erreur", msg.chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect());
        return false;
    }
    adb(&["uninstall", "fr.xadupi.ecrancontrole"], 30); // ancienne version
    configurer();
    fin("ok", format!("KitControl {} installé", version_appli().unwrap_or_default()));
    true
}

pub fn installation() -> Installation {
    INSTALL.lock().unwrap().clone()
}

pub fn statut() -> PhoneStatus {
    let etat = adb(&["get-state"], 3).stdout.trim().to_string();
    let mut s = PhoneStatus {
        connecte: etat == "device",
        etat: if etat.is_empty() { "absent".into() } else { etat },
        apk: apk().is_some(),
        version_apk: VERSION.into(),
        installation: installation(),
        ..Default::default()
    };
    if s.connecte {
        let out = shell("getprop ro.product.model; dumpsys battery | grep level").stdout;
        let mut l = out.lines();
        s.modele = l.next().map(|m| m.trim().to_string());
        s.batterie = l.next().and_then(|b| b.split(':').nth(1)).and_then(|b| b.trim().parse().ok());
        s.appli = version_appli();
    }
    s
}

/// Nombre de branchements vus (la luminosité est réappliquée à chacun).
static BRANCHEMENTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Le tunnel `adb reverse` du téléphone vers le serveur est-il en place ?
fn tunnel_ok() -> bool {
    let port = conf::load().serveur.port;
    let out = adb(&["reverse", "--list"], 5);
    out.stdout.lines().any(|l| l.contains(&format!("tcp:{PHONE_PORT}")) && l.trim_end().ends_with(&format!("tcp:{port}")))
}

/// Surveille le téléphone : à chaque (re)branchement, le reconfigure et rouvre l'appli
/// (installée si elle manque ou n'a pas la version du serveur) ; tant qu'il est branché, rétablit le tunnel s'il saute
/// (redémarrage d'adb, changement de port…).
pub fn surveiller() {
    let mut avant = false;
    loop {
        let maintenant = connecte();
        if maintenant && !avant {
            BRANCHEMENTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            println!("Téléphone branché : reconnexion");
            // Appli absente ou d'une autre version que le serveur : (ré)installation
            if version_appli().as_deref() != Some(VERSION) && apk().is_some() {
                installer();
            } else {
                configurer();
            }
        } else if maintenant && !tunnel_ok() {
            println!("Tunnel adb perdu : rétabli");
            let port = conf::load().serveur.port;
            adb(&["reverse", &format!("tcp:{PHONE_PORT}"), &format!("tcp:{port}")], 10);
        } else if !maintenant && avant {
            println!("Téléphone débranché");
        }
        avant = maintenant;
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Applique la luminosité (selon l'heure) et l'orientation de config.telephone.
pub fn luminosite() {
    let mut dernier: Option<(u8, u64)> = None;
    let mut rotation: Option<(bool, u64)> = None;
    loop {
        let b = BRANCHEMENTS.load(std::sync::atomic::Ordering::Relaxed);
        let t = conf::load().telephone;
        if rotation != Some((t.paysage, b)) {
            let ok = shell(&format!("settings put system user_rotation {}", t.paysage as u8)).ok;
            rotation = ok.then_some((t.paysage, b));
        }
        let niveau = if est_nuit(heure_locale(), t.nuit_debut, t.nuit_fin) { t.luminosite_nuit } else { t.luminosite_jour };
        if dernier != Some((niveau, b)) {
            let ok = shell(&format!("settings put system screen_brightness {niveau}")).ok;
            dernier = ok.then_some((niveau, b));
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Heure locale sans dépendance supplémentaire.
pub fn heure_locale() -> u8 {
    #[cfg(unix)]
    {
        let out = proc::run(&["date", "+%H"], Duration::from_secs(2));
        if let Ok(h) = out.stdout.trim().parse() {
            return h;
        }
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime([u16; 8]);
        extern "system" {
            fn GetLocalTime(t: *mut SystemTime);
        }
        let mut t = SystemTime([0; 8]);
        unsafe { GetLocalTime(&mut t) };
        return t.0[4] as u8;
    }
    #[allow(unreachable_code)]
    12
}
