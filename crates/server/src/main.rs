//! KitControl — serveur : mesures du PC, boutons d'action et pilotage du téléphone.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod apps;
mod conf;
mod http;
mod kituber;
mod obs;
mod phone;
mod pochette;
mod proc;
mod stats;

use kitcontrol_common::VERSION;

const AIDE: &str = "KitControl — un vieux téléphone Android en écran de contrôle du PC

Usage : kitcontrol [OPTION]
  (aucune)          lance le serveur et surveille le téléphone
  --admin           ouvre la fenêtre de réglages
  --setup-phone     configure le téléphone et y ouvre KitControl
  --install-phone   installe l'appli sur le téléphone branché
  --get a.b         affiche une valeur de la config
  --token           affiche le jeton d'administration
  --version         affiche la version";

fn main() {
    // Windows : sans ça, le serveur adb lancé par KitControl ouvre la découverte mDNS
    // (UDP 5353 sur toutes les interfaces) et le pare-feu affiche une alerte au premier
    // branchement. KitControl n'utilise que l'USB. (Avant tout thread : set_var est sûr ici.)
    #[cfg(windows)]
    for v in ["ADB_MDNS", "ADB_MDNS_OPENSCREEN"] {
        std::env::set_var(v, "0");
    }
    if let Err(e) = conf::ensure() {
        eprintln!("Impossible de créer {} : {e}", conf::conf_dir().display());
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["--serve"] => {
            let port = conf::load().serveur.port;
            // Un seul démarrage du serveur adb, AVANT les threads qui l'utilisent : lancés ensemble,
            // ils démarraient chacun un serveur et l'un d'eux plantait (« could not install
            // *smartsocket* listener: Address already in use », adb abort au démarrage du PC).
            std::thread::spawn(|| {
                phone::demarrer_adb();
                std::thread::spawn(phone::luminosite);
                phone::surveiller();
            });
            std::thread::spawn(obs::surveiller);
            println!("KitControl {VERSION} sur http://127.0.0.1:{port}");
            if let Err(e) = http::servir(port) {
                eprintln!("Serveur impossible sur le port {port} : {e}");
                std::process::exit(1);
            }
        }
        ["--admin"] => {
            let _ = proc::spawn(&[proc::sibling_exe("kitcontrol-admin")]);
        }
        ["--setup-phone"] => {
            phone::configurer();
            println!("KitControl lancé sur le téléphone.");
        }
        ["--install-phone"] => {
            println!("En attente du téléphone (acceptez « Autoriser le débogage USB »)…");
            phone::adb(&["wait-for-device"], 600);
            let ok = phone::installer();
            println!("{}", phone::installation().message);
            std::process::exit(if ok { 0 } else { 1 });
        }
        ["--get", cle] => {
            let mut v = serde_json::to_value(conf::load()).unwrap();
            for k in cle.split('.') {
                v = v.get(k).cloned().unwrap_or(serde_json::Value::Null);
            }
            match v {
                serde_json::Value::String(s) => println!("{s}"),
                serde_json::Value::Bool(b) => println!("{}", b as u8),
                v => println!("{v}"),
            }
        }
        ["--token"] => println!("{}", conf::token()),
        ["--version"] => println!("kitcontrol {VERSION}"),
        _ => {
            println!("{AIDE}");
            std::process::exit(2);
        }
    }
}
