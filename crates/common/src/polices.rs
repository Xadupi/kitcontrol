//! Polices des autres écritures (japonais, chinois, coréen, arabe, hébreu, thaï, indiennes…).
//! Les polices intégrées d'egui ne couvrent que le latin, le grec et le cyrillique ; on charge
//! à la demande celles du système, seulement pour les écritures présentes dans les textes
//! affichés (le téléphone a peu de mémoire).

use std::collections::BTreeSet;

/// Écriture d'un caractère, s'il demande une police en plus.
pub fn ecriture(c: char) -> Option<&'static str> {
    let u = c as u32;
    Some(match u {
        0x0530..=0x058F => "armenien",
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => "hebreu",
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => "arabe",
        0x0900..=0x097F => "devanagari",
        0x0980..=0x09FF => "bengali",
        0x0A00..=0x0A7F => "gurmukhi",
        0x0A80..=0x0AFF => "gujarati",
        0x0B80..=0x0BFF => "tamoul",
        0x0C00..=0x0C7F => "telougou",
        0x0C80..=0x0CFF => "kannada",
        0x0D00..=0x0D7F => "malayalam",
        0x0D80..=0x0DFF => "singhalais",
        0x0E00..=0x0E7F => "thai",
        0x0E80..=0x0EFF => "lao",
        0x0F00..=0x0FFF => "tibetain",
        0x1000..=0x109F => "birman",
        0x10A0..=0x10FF | 0x2D00..=0x2D2F => "georgien",
        0x1200..=0x139F => "ethiopien",
        0x1780..=0x17FF => "khmer",
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF65..=0xFF9F => "japonais",
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => "coreen",
        0x2E80..=0x2FDF | 0x3000..=0x303F | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFF64 | 0x20000..=0x2FFFF => "han",
        _ => return None,
    })
}

/// Écritures présentes dans des textes. Les idéogrammes (« han ») d'un texte qui contient
/// aussi des kana sont rendus avec la police japonaise.
pub fn ecritures<'a>(textes: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'static str> {
    let mut v = BTreeSet::new();
    for t in textes {
        let mut han = false;
        let mut kana = false;
        for c in t.chars() {
            match ecriture(c) {
                Some("han") => han = true,
                Some("japonais") => {
                    kana = true;
                    v.insert("japonais");
                }
                Some(e) => {
                    v.insert(e);
                }
                None => {}
            }
        }
        if han {
            v.insert(if kana { "japonais" } else { "han" });
        }
    }
    v
}

/// Fichiers candidats (le premier qui existe est utilisé) : Android, Linux, Windows.
pub fn fichiers(ecriture: &str) -> &'static [&'static str] {
    match ecriture {
        "japonais" => &["/system/fonts/NotoSansJP-Regular.otf", "/system/fonts/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "C:\\Windows\\Fonts\\YuGothR.ttc", "C:\\Windows\\Fonts\\msgothic.ttc"],
        "han" => &["/system/fonts/NotoSansSC-Regular.otf", "/system/fonts/NotoSansCJK-Regular.ttc", "/system/fonts/DroidSansFallback.ttf", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\simsun.ttc"],
        "coreen" => &["/system/fonts/NotoSansKR-Regular.otf", "/system/fonts/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "C:\\Windows\\Fonts\\malgun.ttf"],
        "arabe" => &["/system/fonts/NotoNaskhArabicUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf", "/usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf", "C:\\Windows\\Fonts\\segoeui.ttf"],
        "hebreu" => &["/system/fonts/NotoSansHebrew-Regular.ttf", "/usr/share/fonts/noto/NotoSansHebrew-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf", "C:\\Windows\\Fonts\\segoeui.ttf"],
        "thai" => &["/system/fonts/NotoSansThaiUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansThai-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf", "C:\\Windows\\Fonts\\LeelawUI.ttf", "C:\\Windows\\Fonts\\tahoma.ttf"],
        "lao" => &["/system/fonts/NotoSansLaoUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansLao-Regular.ttf", "C:\\Windows\\Fonts\\LeelawUI.ttf"],
        "khmer" => &["/system/fonts/NotoSansKhmerUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansKhmer-Regular.ttf", "C:\\Windows\\Fonts\\LeelawUI.ttf"],
        "birman" => &["/system/fonts/NotoSansMyanmarUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansMyanmar-Regular.ttf", "C:\\Windows\\Fonts\\mmrtext.ttf"],
        "devanagari" => &["/system/fonts/NotoSansDevanagariUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "bengali" => &["/system/fonts/NotoSansBengaliUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansBengali-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "gurmukhi" => &["/system/fonts/NotoSansGurmukhiUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansGurmukhi-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "gujarati" => &["/system/fonts/NotoSansGujaratiUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansGujarati-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "tamoul" => &["/system/fonts/NotoSansTamilUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansTamil-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "telougou" => &["/system/fonts/NotoSansTeluguUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansTelugu-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "kannada" => &["/system/fonts/NotoSansKannadaUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansKannada-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "malayalam" => &["/system/fonts/NotoSansMalayalamUI-Regular.ttf", "/usr/share/fonts/noto/NotoSansMalayalam-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "singhalais" => &["/system/fonts/NotoSansSinhala-Regular.ttf", "/usr/share/fonts/noto/NotoSansSinhala-Regular.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"],
        "tibetain" => &["/system/fonts/NotoSansTibetan-Regular.ttf", "/usr/share/fonts/noto/NotoSansTibetan-Regular.ttf", "C:\\Windows\\Fonts\\himalaya.ttf"],
        "georgien" => &["/system/fonts/NotoSansGeorgian-Regular.ttf", "/usr/share/fonts/noto/NotoSansGeorgian-Regular.ttf", "C:\\Windows\\Fonts\\sylfaen.ttf"],
        "armenien" => &["/system/fonts/NotoSansArmenian-Regular.ttf", "/usr/share/fonts/noto/NotoSansArmenian-Regular.ttf", "C:\\Windows\\Fonts\\sylfaen.ttf"],
        "ethiopien" => &["/system/fonts/NotoSansEthiopic-Regular.ttf", "/usr/share/fonts/noto/NotoSansEthiopic-Regular.ttf", "C:\\Windows\\Fonts\\ebrima.ttf"],
        _ => &[],
    }
}

/// Premier fichier de police existant pour une écriture.
pub fn fichier(ecriture: &str) -> Option<&'static str> {
    fichiers(ecriture).iter().copied().find(|p| std::path::Path::new(p).exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detection() {
        let e = ecritures(["Bonjour", "東京事変", "ありがとう 世界", "안녕", "مرحبا", "שלום", "สวัสดี", "नमस्ते"]);
        for k in ["han", "japonais", "coreen", "arabe", "hebreu", "thai", "devanagari"] {
            assert!(e.contains(k), "{k}");
        }
        assert!(ecritures(["Héllo Привет Ελλάδα"]).is_empty());
        // kana + kanji dans le même texte : police japonaise seulement
        assert_eq!(ecritures(["ありがとう世界"]).into_iter().collect::<Vec<_>>(), vec!["japonais"]);
    }
}
