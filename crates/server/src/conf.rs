//! Emplacements, chargement et enregistrement de la configuration.
//!   Linux   : ~/.config/kitcontrol/
//!   Windows : %APPDATA%\KitControl\

use kitcontrol_common::{Config, DEFAULT_CONFIG_LINUX, DEFAULT_CONFIG_WINDOWS};
use rand::{distributions::Alphanumeric, Rng};
use std::path::PathBuf;
use std::{fs, io};

pub fn conf_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join(if cfg!(windows) { "KitControl" } else { "kitcontrol" })
}

pub fn config_path() -> PathBuf {
    conf_dir().join("config.json")
}

pub fn user_icons() -> PathBuf {
    conf_dir().join("icons")
}

fn token_path() -> PathBuf {
    conf_dir().join("token")
}

/// Dossiers où chercher les données installées (icônes, APK, adb…).
pub fn data_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        v.push(exe_dir.clone());
        v.push(exe_dir.join("../share/kitcontrol"));
        v.push(exe_dir.join("../../packaging/dist")); // développement : target/release
        v.push(exe_dir.join("../.."));
    }
    v.push(PathBuf::from("/usr/share/kitcontrol"));
    v.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    v
}

pub fn find_data(rel: &str) -> Option<PathBuf> {
    data_dirs().into_iter().map(|d| d.join(rel)).find(|p| p.exists())
}

/// Crée le dossier de config, la config par défaut et le jeton d'administration.
pub fn ensure() -> io::Result<()> {
    fs::create_dir_all(user_icons())?;
    if !config_path().exists() {
        let txt = if cfg!(windows) { DEFAULT_CONFIG_WINDOWS } else { DEFAULT_CONFIG_LINUX };
        fs::write(config_path(), txt)?;
    }
    if !token_path().exists() {
        let t: String = rand::thread_rng().sample_iter(&Alphanumeric).take(32).map(char::from).collect();
        fs::write(token_path(), t)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(token_path(), fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(())
}

pub fn load() -> Config {
    match fs::read_to_string(config_path()) {
        Ok(txt) => serde_json::from_str(&txt).unwrap_or_else(|e| {
            eprintln!("config.json invalide ({e}) : config par défaut utilisée");
            Config::par_defaut()
        }),
        Err(_) => Config::par_defaut(),
    }
}

pub fn save(cfg: &Config) -> Result<(), String> {
    cfg.valider()?;
    let txt = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())? + "\n";
    let tmp = config_path().with_extension("json.tmp");
    fs::write(&tmp, txt).map_err(|e| e.to_string())?;
    fs::rename(&tmp, config_path()).map_err(|e| e.to_string())
}

pub fn token() -> String {
    fs::read_to_string(token_path()).unwrap_or_default().trim().to_string()
}

/// Révision de la config : change dès que `config.json` ou le dossier d'icônes change.
/// Le téléphone la consulte souvent (`/api/rev`) pour se mettre à jour aussitôt.
pub fn revision() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let marque = |p: &std::path::Path, h: &mut std::collections::hash_map::DefaultHasher| {
        if let Ok(m) = fs::metadata(p) {
            m.len().hash(h);
            m.modified().ok().hash(h);
        }
    };
    marque(&config_path(), &mut h);
    if let Ok(rd) = fs::read_dir(user_icons()) {
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            p.hash(&mut h);
            marque(&p, &mut h);
        }
    }
    // thème d'icônes du système : le téléphone recharge ses icônes quand il change ou est régénéré
    if let Some(t) = crate::apps::nom_theme_actif() {
        t.hash(&mut h);
        for r in [crate::apps::home().join(".local/share/icons"), std::path::PathBuf::from("/usr/share/icons")] {
            marque(&r.join(&t), &mut h);
            marque(&r.join(&t).join("index.theme"), &mut h);
        }
    }
    h.finish()
}
