//! Pilotage de KiTuber (avatar PNGTuber) par sa télécommande locale : http://127.0.0.1:45891,
//! jeton `X-KiTuber-Token` lu dans le dossier de config de KiTuber (`kituber/ipc.token`).
//! Action : ["@kituber", "muet" | "sourdine" | "suivi" | "expression <nom>"]
//!   noms d'expression : repos, cligne, entrouvert, semi-ouvert, parle, sourire, sourire-parle,
//!   etonne, etonne-parle, fache, fache-parle, triste, triste-parle, concentre, concentre-parle

use kitcontrol_common::KituberEtat;
use std::time::Duration;

const URL: &str = "http://127.0.0.1:45891";

fn jeton() -> Option<String> {
    let p = dirs::config_dir()?.join("kituber/ipc.token");
    std::fs::read_to_string(p).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_millis(400)).build()
}

/// État de KiTuber, ou None s'il ne tourne pas.
pub fn etat() -> Option<KituberEtat> {
    let t = jeton()?;
    agent().get(&format!("{URL}/etat")).set("X-KiTuber-Token", &t).call().ok()?.into_string().ok().and_then(|t| serde_json::from_str(&t).ok())
}

pub fn executer(args: &[String]) -> Result<(), String> {
    let t = jeton().ok_or("KiTuber n'a jamais été lancé (pas de jeton)")?;
    agent()
        .post(&format!("{URL}/commande"))
        .set("X-KiTuber-Token", &t)
        .send_string(&args.join(" "))
        .map_err(|e| format!("KiTuber injoignable (lancé ?) : {e}"))?;
    Ok(())
}
