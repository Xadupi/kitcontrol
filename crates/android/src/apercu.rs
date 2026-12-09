//! Aperçu de l'écran du téléphone sur le PC (1280x720 à l'échelle 2).
fn main() -> eframe::Result {
    let url = std::env::args().nth(1).unwrap_or_else(|| "http://127.0.0.1:8765".into());
    // Taille de la fenêtre : 2e argument « LxH » (ex. 1000x400), pour tester d'autres écrans
    let (w, h) = std::env::args()
        .nth(2)
        .and_then(|t| t.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
        .unwrap_or((640.0, 360.0));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([w, h]).with_title("KitControl — aperçu"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native("KitControl", options, Box::new(move |cc| Ok(Box::new(kitcontrol::App::new(cc, url)))))
}
