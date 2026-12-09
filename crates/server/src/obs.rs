//! Pilotage d'OBS Studio par obs-websocket v5 (intégré à OBS ≥ 28 :
//! Outils → Paramètres du serveur WebSocket). Action : ["@obs", "<commande>", "<argument>"]
//!   enregistrer | diffuser | pause | replay | camera-virtuelle
//!   scene <nom> | muet <source> | cacher <source> (ex. couper la caméra dans la scène en cours)
//!   | <RequestType obs-websocket> [<JSON>]

use base64::Engine;
use kitcontrol_common::{ObsEtat, Serveur};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::Duration;
use tungstenite::{Message, WebSocket};

type Ws = WebSocket<TcpStream>;

fn b64_sha(s: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(Sha256::digest(s.as_bytes()))
}

fn lire(ws: &mut Ws, op: u64) -> Result<Value, String> {
    loop {
        match ws.read().map_err(|e| e.to_string())? {
            Message::Text(t) => {
                let v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
                if v["op"] == op {
                    return Ok(v["d"].clone());
                }
            }
            Message::Close(f) => {
                let raison = f.map(|f| f.reason.to_string()).unwrap_or_default();
                return Err(if raison.contains("uthentication") { "OBS : mot de passe incorrect".into() } else { format!("OBS a fermé la connexion {raison}") });
            }
            _ => {}
        }
    }
}

fn connecter(cfg: &Serveur) -> Result<Ws, String> {
    let adr = format!("127.0.0.1:{}", cfg.obs_port);
    let tcp = TcpStream::connect_timeout(&adr.parse().map_err(|_| "port OBS invalide")?, Duration::from_secs(1))
        .map_err(|_| "OBS injoignable (lancé ? serveur WebSocket activé ?)".to_string())?;
    tcp.set_read_timeout(Some(Duration::from_secs(3))).ok();
    let (mut ws, _) = tungstenite::client(format!("ws://{adr}"), tcp).map_err(|e| e.to_string())?;
    let hello = lire(&mut ws, 0)?;
    let mut ident = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
    if let Some(a) = hello.get("authentication") {
        let secret = b64_sha(&format!("{}{}", cfg.obs_mot_de_passe, a["salt"].as_str().unwrap_or("")));
        ident["authentication"] = json!(b64_sha(&format!("{secret}{}", a["challenge"].as_str().unwrap_or(""))));
    }
    ws.send(Message::Text(json!({ "op": 1, "d": ident }).to_string())).map_err(|e| e.to_string())?;
    lire(&mut ws, 2)?;
    Ok(ws)
}

fn requete(ws: &mut Ws, type_: &str, data: Value) -> Result<Value, String> {
    let d = json!({ "requestType": type_, "requestId": "k", "requestData": data });
    ws.send(Message::Text(json!({ "op": 6, "d": d }).to_string())).map_err(|e| e.to_string())?;
    let r = lire(ws, 7)?;
    if r["requestStatus"]["result"] == true {
        Ok(r["responseData"].clone())
    } else {
        Err(format!("OBS : {}", r["requestStatus"]["comment"].as_str().unwrap_or(type_)))
    }
}

/// Exécute une action `@obs`.
pub fn executer(cfg: &Serveur, args: &[String]) -> Result<(), String> {
    let a = |i: usize| args.get(i).cloned().unwrap_or_default();
    let (t, d) = match a(0).as_str() {
        "enregistrer" => ("ToggleRecord", json!({})),
        "diffuser" => ("ToggleStream", json!({})),
        "pause" => ("ToggleRecordPause", json!({})),
        "replay" => ("SaveReplayBuffer", json!({})),
        "camera-virtuelle" => ("ToggleVirtualCam", json!({})),
        "scene" => ("SetCurrentProgramScene", json!({ "sceneName": a(1) })),
        "muet" => ("ToggleInputMute", json!({ "inputName": a(1) })),
        "cacher" => {
            let mut ws = connecter(cfg)?;
            let scene = requete(&mut ws, "GetCurrentProgramScene", json!({}))?["currentProgramSceneName"].as_str().unwrap_or("").to_string();
            let id = requete(&mut ws, "GetSceneItemId", json!({ "sceneName": scene, "sourceName": a(1) }))
                .map_err(|_| format!("OBS : « {} » n'est pas dans la scène « {scene} »", a(1)))?["sceneItemId"]
                .clone();
            let visible = requete(&mut ws, "GetSceneItemEnabled", json!({ "sceneName": scene, "sceneItemId": id }))?["sceneItemEnabled"] == true;
            requete(&mut ws, "SetSceneItemEnabled", json!({ "sceneName": scene, "sceneItemId": id, "sceneItemEnabled": !visible }))?;
            rafraichir(cfg);
            return Ok(());
        }
        "" => return Err("@obs : commande manquante".into()),
        autre => {
            let d = if a(1).is_empty() { json!({}) } else { serde_json::from_str(&a(1)).map_err(|e| format!("@obs : JSON invalide ({e})"))? };
            return requete(&mut connecter(cfg)?, autre, d).map(|_| ()).inspect(|_| rafraichir(cfg));
        }
    };
    requete(&mut connecter(cfg)?, t, d)?;
    rafraichir(cfg);
    Ok(())
}

static ETAT: Mutex<Option<ObsEtat>> = Mutex::new(None);

fn mesurer(cfg: &Serveur) -> Option<ObsEtat> {
    let mut ws = connecter(cfg).ok()?;
    let rec = requete(&mut ws, "GetRecordStatus", json!({})).unwrap_or_default();
    let st = requete(&mut ws, "GetStreamStatus", json!({})).unwrap_or_default();
    let sc = requete(&mut ws, "GetCurrentProgramScene", json!({})).unwrap_or_default();
    // Sources des boutons « muet » / « cacher » : état de chacune
    let (mut muets, mut caches) = (Vec::new(), Vec::new());
    let scene = sc["currentProgramSceneName"].as_str().unwrap_or("").to_string();
    for act in crate::conf::load().actions {
        if act.cmd.first().map(String::as_str) != Some("@obs") || act.cmd.len() < 3 {
            continue;
        }
        let src = act.cmd[2].clone();
        match act.cmd[1].as_str() {
            "muet" => {
                if requete(&mut ws, "GetInputMute", json!({ "inputName": src })).is_ok_and(|r| r["inputMuted"] == true) {
                    muets.push(src);
                }
            }
            "cacher" => {
                let id = requete(&mut ws, "GetSceneItemId", json!({ "sceneName": scene, "sourceName": src })).map(|r| r["sceneItemId"].clone());
                if let Ok(id) = id {
                    if requete(&mut ws, "GetSceneItemEnabled", json!({ "sceneName": scene, "sceneItemId": id })).is_ok_and(|r| r["sceneItemEnabled"] == false) {
                        caches.push(src);
                    }
                }
            }
            _ => {}
        }
    }
    let _ = ws.close(None);
    Some(ObsEtat {
        muets,
        caches,
        enregistre: rec["outputActive"] == true,
        pause: rec["outputPaused"] == true,
        diffuse: st["outputActive"] == true,
        scene: sc["currentProgramSceneName"].as_str().unwrap_or("").into(),
        duree: rec["outputTimecode"].as_str().unwrap_or("").split('.').next().unwrap_or("").into(),
    })
}

fn rafraichir(cfg: &Serveur) {
    *ETAT.lock().unwrap() = mesurer(cfg);
}

/// Sources d'OBS (entrées audio/vidéo + éléments de la scène en cours), pour les réglages.
pub fn sources(cfg: &Serveur) -> Result<Vec<String>, String> {
    let mut ws = connecter(cfg)?;
    let mut v: Vec<String> = Vec::new();
    for i in requete(&mut ws, "GetInputList", json!({}))?["inputs"].as_array().cloned().unwrap_or_default() {
        if let Some(n) = i["inputName"].as_str() {
            v.push(n.into());
        }
    }
    let scene = requete(&mut ws, "GetCurrentProgramScene", json!({}))?["currentProgramSceneName"].as_str().unwrap_or("").to_string();
    for i in requete(&mut ws, "GetSceneItemList", json!({ "sceneName": scene }))?["sceneItems"].as_array().cloned().unwrap_or_default() {
        if let Some(n) = i["sourceName"].as_str() {
            if !v.iter().any(|x| x == n) {
                v.push(n.into());
            }
        }
    }
    Ok(v)
}

/// État d'OBS (None si OBS n'est pas lancé ou si l'intégration est désactivée).
pub fn etat() -> Option<ObsEtat> {
    ETAT.lock().unwrap().clone()
}

/// Suit l'état d'OBS en arrière-plan (toutes les 2 s).
pub fn surveiller() {
    loop {
        let cfg = crate::conf::load().serveur;
        if cfg.obs {
            rafraichir(&cfg);
        } else {
            *ETAT.lock().unwrap() = None;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn auth() {
        // Exemple de la documentation obs-websocket
        let secret = super::b64_sha("supersecretpasswordlM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=");
        let auth = super::b64_sha(&format!("{secret}+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="));
        assert_eq!(auth, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }
}

