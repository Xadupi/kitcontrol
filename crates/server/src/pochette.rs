//! Pochette du morceau en cours (mpris:artUrl) : fichier local, http(s) ou data:,
//! recadrée au carré et rendue en PNG pour le téléphone.

use base64::Engine;
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;

/// Dernier rendu : (adresse, taille) → PNG.
static CACHE: Mutex<Option<(String, u32, Option<Vec<u8>>)>> = Mutex::new(None);

fn charger(url: &str) -> Option<Vec<u8>> {
    if let Some(chemin) = url.strip_prefix("file://") {
        let chemin = crate::http::decode_url(chemin);
        let f = std::fs::File::open(chemin).ok()?;
        let mut v = Vec::new();
        f.take(20 * 1024 * 1024).read_to_end(&mut v).ok()?;
        return Some(v);
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        let r = ureq::AgentBuilder::new().timeout(Duration::from_secs(5)).build().get(url).call().ok()?;
        let mut v = Vec::new();
        r.into_reader().take(20 * 1024 * 1024).read_to_end(&mut v).ok()?;
        return Some(v);
    }
    if let Some(d) = url.strip_prefix("data:") {
        let (_, b64) = d.split_once(";base64,")?;
        return base64::engine::general_purpose::STANDARD.decode(b64).ok();
    }
    None
}

fn rendre(url: &str, taille: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory(&charger(url)?).ok()?;
    let img = img.resize_to_fill(taille, taille, image::imageops::FilterType::Triangle);
    let mut png = Vec::new();
    img.to_rgba8().write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

/// PNG carré de `taille` px de la pochette `url`.
pub fn png(url: &str, taille: u32) -> Option<Vec<u8>> {
    let taille = taille.clamp(16, 512);
    if let Some((u, t, p)) = CACHE.lock().unwrap().as_ref() {
        if u == url && *t == taille {
            return p.clone();
        }
    }
    let p = rendre(url, taille);
    *CACHE.lock().unwrap() = Some((url.to_string(), taille, p.clone()));
    p
}

#[cfg(test)]
mod tests {
    #[test]
    fn fichier_local() {
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/kitcontrol.png").canonicalize().unwrap();
        let png = super::png(&format!("file://{}", f.display()), 64).expect("pochette");
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (64, 64));
        assert!(super::png("file:///introuvable.jpg", 64).is_none());
        assert!(super::png("ftp://x", 64).is_none());
    }
}
