//! Exécution des boutons d'action, dont les actions intégrées multiplateformes :
//!   ["@touche", "lecture|suivant|precedent|muet|volume+|volume-"], ["@admin"], ["@verrouiller"],
//!   ["@obs", …] (voir obs.rs), ["@kituber", …] (voir kituber.rs)

use crate::proc;
#[cfg(not(windows))]
use std::time::Duration;

pub fn executer(cmd: &[String]) -> std::io::Result<()> {
    match cmd.first().map(String::as_str) {
        Some("@touche") => {
            touche(cmd.get(1).map(String::as_str).unwrap_or(""));
            Ok(())
        }
        Some("@admin") => proc::spawn(&[proc::sibling_exe("kitcontrol-admin")]),
        Some("@kituber") => crate::kituber::executer(&cmd[1..]).map_err(std::io::Error::other),
        Some("@obs") => crate::obs::executer(&crate::conf::load().serveur, &cmd[1..]).map_err(std::io::Error::other),
        Some("@verrouiller") => {
            verrouiller();
            Ok(())
        }
        _ => proc::spawn(cmd),
    }
}

#[cfg(windows)]
pub fn touche(nom: &str) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
    let vk: u8 = match nom {
        "lecture" => 0xB3,
        "suivant" => 0xB0,
        "precedent" => 0xB1,
        "muet" => 0xAD,
        "volume-" => 0xAE,
        "volume+" => 0xAF,
        _ => return,
    };
    unsafe {
        keybd_event(vk, 0, 0, 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}

#[cfg(not(windows))]
pub fn touche(nom: &str) {
    let args: &[&str] = match nom {
        "lecture" => &["playerctl", "play-pause"],
        "suivant" => &["playerctl", "next"],
        "precedent" => &["playerctl", "previous"],
        "muet" => &["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"],
        "volume-" => &["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"],
        "volume+" => &["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"],
        _ => return,
    };
    // Commandes du lecteur : celui affiché sur le téléphone (sinon celui par défaut de playerctl)
    let lecteur = crate::stats::lecteur_courant();
    if args[0] == "playerctl" && !lecteur.is_empty() {
        proc::run(&["playerctl", "-p", &lecteur, args[1]], Duration::from_secs(3));
        return;
    }
    proc::run(args, Duration::from_secs(3));
}

fn verrouiller() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Shutdown::LockWorkStation();
    }
    #[cfg(not(windows))]
    proc::run(&["loginctl", "lock-session"], Duration::from_secs(3));
}
