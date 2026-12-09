//! API HTTP (127.0.0.1 uniquement ; le téléphone passe par `adb reverse`).
//!
//! Publique (téléphone) :
//!   GET  /api/config, /api/rev, /api/stats, /api/pochette?t=<px>, /api/icone?v=<icône>&t=<px>
//!   POST /api/action/<id>, /api/media/{play-pause,next,previous}
//! Administration (en-tête X-Token obligatoire) :
//!   GET  /api/admin/{config,apps,icons,status,obs-sources}
//!   PUT  /api/admin/config
//!   POST /api/admin/{icon,test,relancer,installer}

use crate::{actions, apps, conf, phone, stats::Collecteur};
use base64::Engine;
use kitcontrol_common::{Config, ServerStatus, VERSION};
use serde::Deserialize;
use std::io::Read;
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Method, Request, Response, Server};

type Resp = Response<std::io::Cursor<Vec<u8>>>;

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

fn bytes(code: u16, body: Vec<u8>, ctype: &str) -> Resp {
    Response::from_data(body)
        .with_status_code(code)
        .with_header(header("Content-Type", ctype))
        .with_header(header("Cache-Control", "no-store"))
}

fn json<T: serde::Serialize>(v: &T) -> Resp {
    bytes(200, serde_json::to_vec(v).unwrap_or_default(), "application/json")
}

fn erreur(code: u16, msg: &str) -> Resp {
    bytes(code, serde_json::to_vec(&serde_json::json!({ "erreur": msg })).unwrap(), "application/json")
}

fn vide() -> Resp {
    bytes(204, Vec::new(), "text/plain")
}

pub fn decode_url(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query(url: &str, cle: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == cle).then(|| decode_url(v))
    })
}

fn egal_temps_constant(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn lire_corps<T: for<'de> Deserialize<'de>>(req: &mut Request) -> Result<T, String> {
    let mut buf = Vec::new();
    req.as_reader().take(8 * 1024 * 1024 + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() > 8 * 1024 * 1024 {
        return Err("requête trop grosse".into());
    }
    serde_json::from_slice(&buf).map_err(|e| format!("JSON invalide : {e}"))
}

pub fn servir(port: u16) -> std::io::Result<()> {
    let server = Arc::new(Server::http(("127.0.0.1", port)).map_err(std::io::Error::other)?);
    let collecteur = Arc::new(Mutex::new(Collecteur::new()));
    let mut fils = Vec::new();
    for _ in 0..4 {
        let (server, collecteur) = (server.clone(), collecteur.clone());
        fils.push(std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let resp = router(&mut req, &collecteur);
                let _ = req.respond(resp);
            }
        }));
    }
    for f in fils {
        let _ = f.join();
    }
    Ok(())
}

fn router(req: &mut Request, collecteur: &Mutex<Collecteur>) -> Resp {
    let url = req.url().to_string();
    let chemin = decode_url(url.split('?').next().unwrap_or(""));
    let methode = req.method().clone();

    if let Some(admin) = chemin.strip_prefix("/api/admin/") {
        let jeton = req.headers().iter().find(|h| h.field.equiv("X-Token")).map(|h| h.value.as_str().to_string());
        if !egal_temps_constant(&jeton.unwrap_or_default(), &conf::token()) {
            return erreur(403, "jeton invalide");
        }
        return router_admin(req, &methode, admin);
    }

    match (&methode, chemin.as_str()) {
        (Method::Get, "/api/config") => json(&conf::load().publique()),
        (Method::Get, "/api/pochette") => {
            // Seule la pochette du morceau en cours est servie (pas d'adresse arbitraire)
            let t = query(&url, "t").and_then(|t| t.parse().ok()).unwrap_or(128);
            let art = crate::stats::pochette_courante();
            match (!art.is_empty()).then(|| crate::pochette::png(&art, t)).flatten() {
                Some(png) => bytes(200, png, "image/png"),
                None => erreur(404, "pas de pochette"),
            }
        }
        (Method::Get, "/api/rev") => bytes(200, conf::revision().to_string().into_bytes(), "text/plain"),
        (Method::Get, "/api/stats") => {
            let cfg = conf::load();
            json(&collecteur.lock().unwrap().mesurer(&cfg))
        }
        (Method::Get, "/api/icone") => {
            // Icônes modifiées sur le disque : on oublie les rendus en cache
            static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let rev = conf::revision();
            if REV.swap(rev, std::sync::atomic::Ordering::Relaxed) != rev {
                apps::vider_cache();
            }
            let v = query(&url, "v").unwrap_or_default();
            let t = query(&url, "t").and_then(|t| t.parse().ok()).unwrap_or(96);
            match apps::rendu_png(&v, t) {
                Some(png) => bytes(200, png, "image/png"),
                None => erreur(404, "icône introuvable"),
            }
        }
        (Method::Post, p) if p.starts_with("/api/media/") => {
            let t = match &p[11..] {
                "play-pause" => "lecture",
                "next" => "suivant",
                "previous" => "precedent",
                _ => return erreur(404, "introuvable"),
            };
            actions::touche(t);
            vide()
        }
        (Method::Post, p) if p.starts_with("/api/action/") => {
            let id = &p[12..];
            let cfg = conf::load();
            match cfg.actions.iter().find(|a| a.id == id) {
                Some(a) => match actions::executer(&a.cmd) {
                    Ok(()) => vide(),
                    Err(e) => erreur(500, &e.to_string()),
                },
                None => erreur(404, "action inconnue"),
            }
        }
        (Method::Get, "/") => bytes(200, format!("KitControl {VERSION}").into_bytes(), "text/plain"),
        _ => erreur(404, "introuvable"),
    }
}

#[derive(Deserialize)]
struct Upload {
    nom: String,
    donnees: String,
}

#[derive(Deserialize)]
struct Test {
    cmd: Vec<String>,
}

fn router_admin(req: &mut Request, methode: &Method, chemin: &str) -> Resp {
    match (methode, chemin) {
        (Method::Get, "config") => json(&conf::load()),
        (Method::Get, "apps") => json(&apps::lister()),
        (Method::Get, "icons") => json(&apps::lister_icones()),
        (Method::Get, "obs-sources") => match crate::obs::sources(&conf::load().serveur) {
            Ok(v) => json(&v),
            Err(e) => erreur(502, &e),
        },
        (Method::Get, "status") => json(&ServerStatus {
            telephone: phone::statut(),
            config: conf::config_path().to_string_lossy().into_owned(),
            version: VERSION.into(),
        }),
        (Method::Put, "config") => match lire_corps::<Config>(req).and_then(|c| conf::save(&c)) {
            Ok(()) => json(&serde_json::json!({ "ok": true })),
            Err(e) => erreur(400, &e),
        },
        (Method::Post, "icon") => {
            let r = lire_corps::<Upload>(req).and_then(|u| {
                let nom: String = std::path::Path::new(&u.nom)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' })
                    .collect();
                let ext = nom.rsplit('.').next().unwrap_or("").to_lowercase();
                if !apps::IMG_EXT.contains(&ext.as_str()) {
                    return Err("format d'image non pris en charge".into());
                }
                let data = base64::engine::general_purpose::STANDARD.decode(u.donnees.trim()).map_err(|e| e.to_string())?;
                std::fs::write(conf::user_icons().join(&nom), data).map_err(|e| e.to_string())?;
                apps::vider_cache();
                Ok(nom)
            });
            match r {
                Ok(nom) => json(&serde_json::json!({ "nom": nom })),
                Err(e) => erreur(400, &e),
            }
        }
        (Method::Post, "test") => match lire_corps::<Test>(req).and_then(|t| actions::executer(&t.cmd).map_err(|e| e.to_string())) {
            Ok(()) => json(&serde_json::json!({ "ok": true })),
            Err(e) => erreur(400, &e),
        },
        (Method::Post, "relancer") => {
            std::thread::spawn(phone::configurer);
            json(&serde_json::json!({ "ok": true }))
        }
        (Method::Post, "installer") => {
            if phone::installation().etat != "en cours" {
                std::thread::spawn(phone::installer);
            }
            json(&serde_json::json!({ "ok": true }))
        }
        _ => erreur(404, "introuvable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url() {
        assert_eq!(decode_url("app%3Aorg.kde.x+y"), "app:org.kde.x y");
        assert_eq!(query("/api/icone?v=%F0%9F%8E%AE&t=64", "v").unwrap(), "🎮");
        assert_eq!(query("/api/icone?v=a&t=64", "t").unwrap(), "64");
        assert_eq!(decode_url("100%"), "100%");
    }
}
