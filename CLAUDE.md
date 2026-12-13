# KitControl

Transforme un vieux téléphone Android branché en USB en écran de contrôle du PC :
specs (CPU, RAM, disque, batterie, réseau, GPU), lecteur de musique et grille de
boutons qui lancent des commandes sur le PC. Tout est en **Rust**. Interface en français.

Téléphone cible : ZTE Blade A506 — Android 6.0.1 (API 23), armeabi-v7a, 1 Go de RAM,
720x1280, Adreno 304 (GLES 3.0). PC : Arch Linux, KDE Plasma (Wayland), PipeWire.
Windows est aussi pris en charge (serveur + réglages).

## Architecture

```
Téléphone : appli Rust (egui, NativeActivity)
   │  http://127.0.0.1:8765 ── adb reverse ──▶ PC 127.0.0.1:<serveur.port>
   ▼
kitcontrol (serveur HTTP, tiny_http)  ◀── kitcontrol-admin (réglages, egui, jeton)
```

| Crate | Binaire | Rôle |
|---|---|---|
| `crates/common` | — | Types partagés (`Config`, `Stats`, `PhoneStatus`…), config par défaut (`include_str!`), utilitaires (`split_cmd`, `icone`, `couleur`…) |
| `crates/server` | `kitcontrol` | API HTTP, mesures (sysinfo), actions, icônes (rendu PNG via resvg/image), pilotage adb (`phone.rs` : configuration, installation, luminosité, surveillance du branchement) |
| `crates/admin` | `kitcontrol-admin` | Fenêtre de réglages egui. Démarre le serveur s'il ne tourne pas |
| `crates/android` | `libkitcontrol.so` (+ `apercu` sur PC) | Écran du téléphone, egui sur NativeActivity |

Sécurité — à conserver :
- Le serveur n'écoute que sur `127.0.0.1` ; le téléphone passe par `adb reverse`.
  Le port vu par le téléphone est toujours `PHONE_PORT` (8765), quel que soit `serveur.port`.
- `/api/admin/*` exige l'en-tête `X-Token` (fichier `token` du dossier de config,
  inconnu du téléphone). Toute route qui écrit la config ou lance une commande
  arbitraire passe par là. `/api/action/<id>` ne lance que les commandes de la config.

## Config

Synchro en direct : les réglages s'enregistrent seuls (400 ms après la dernière modif) ;
le téléphone interroge `/api/rev` (empreinte de `config.json` + `icons/`) toutes les 0,5 s
et recharge config et icônes dès qu'elle change. Le serveur rétablit `adb reverse` s'il saute
et réapplique luminosité/rotation à chaque rebranchement (`phone::surveiller`).

`~/.config/kitcontrol/config.json` (Windows : `%APPDATA%\KitControl\`), créée depuis
`config.default.json` / `config.default.windows.json`. Relue à chaque requête
(sauf `serveur.port`). Icônes utilisateur : `<config>/icons/`.

- Action : `{"id","label","icone","cmd":[argv]}`. Actions intégrées multiplateformes :
  `["@touche","lecture|suivant|precedent|muet|volume+|volume-"]`, `["@verrouiller"]`, `["@admin"]`,
  `["@obs","enregistrer|diffuser|pause|replay|camera-virtuelle|scene <nom>|muet <source>|cacher <source>"]`
  (obs-websocket v5, `crates/server/src/obs.rs`, réglages `serveur.obs*` ; l'état OBS est
  dans `Stats.obs` et allume les boutons @obs / le voyant REC-LIVE du téléphone).
  `["@kituber","muet|sourdine|suivi|expression <nom>"]` : télécommande de KiTuber
  (`crates/server/src/kituber.rs` → `http://127.0.0.1:45891`, jeton `X-KiTuber-Token` lu dans
  `<config>/kituber/ipc.token`). État dans `Stats.kituber` (interrogé seulement si un bouton
  @kituber existe) ; le téléphone allume ces boutons (couleur d'accent). Même expression = retour en auto.
  Les expressions « sourire, etonne, fache, triste, concentre » n'existent qu'avec le suivi du visage actif.
- Boutons bascule : `Stats.actifs` = ids des boutons « allumés » (`stats::actifs`) : `wpctl set-mute <cible> toggle`
  et `@touche muet` (état lu par `wpctl get-volume`), `@touche lecture` (`playerctl status`). Linux seulement.
  Après un appui, le téléphone relit les mesures ~150 ms plus tard (`Partage::relire`) au lieu d'attendre la période.
- Icône : émoji/texte, fichier de `icons/`, ou `app:<id .desktop>` (thèmes freedesktop).
  Les images sont rendues en PNG par le serveur (`/api/icone?v=…&t=<px>`).

## Commandes

```bash
cargo test --release -p kitcontrol-common -p kitcontrol
cargo run --release -p kitcontrol                       # serveur
cargo run --release -p kitcontrol-admin                 # réglages
cargo run --release -p kitcontrol-android --bin apercu --features apercu   # aperçu de l'écran du téléphone
packaging/android/build-apk.sh --install                # APK + installation
packaging/build-all.sh [linux|windows]                  # tout → dist/
systemctl --user restart kitcontrol ; journalctl --user -u kitcontrol -f
adb exec-out screencap -p > /tmp/ecran.png              # capture du téléphone
```

Le service installé exécute `/usr/bin/kitcontrol` (paquet). Pour tester une modif
du serveur : `systemctl --user stop kitcontrol` puis `cargo run`, ou reconstruire
le paquet (`packaging/build-all.sh linux` puis `sudo pacman -U dist/kitcontrol-*.pkg.tar.zst`).

## Packaging (`packaging/`)

- `.deb` : cargo-deb (`[package.metadata.deb]` dans `crates/server/Cargo.toml`)
- `.rpm` : cargo-generate-rpm (`[package.metadata.generate-rpm]`)
- Arch : `packaging/linux/PKGBUILD` (makepkg)
- Windows : cross-compilation `x86_64-pc-windows-gnu` (mingw), `.zip` portable et installeur
  graphique `kitcontrol-<v>-setup.exe` (NSIS : `packaging/windows/kitcontrol.nsi`, français,
  image latérale `installeur-cote.svg`, silencieux avec `/S`). `adb.exe` (platform-tools) est embarqué.
  L'installeur arrête serveur/réglages/adb avant de remplacer les fichiers, redémarre le serveur
  (sans droits admin) et désinstalle les anciens `.msi` (UpgradeCode `{8C3B4E12-…}`, ≤ 1.6.0).
  `mesa\` : copie de `kitcontrol-admin.exe` + OpenGL logiciel Mesa (llvmpipe, mesa-dist-win) ;
  les réglages s'y relancent quand le PC n'a pas OpenGL 2.0 (VM, RDP, pilote de base).
  Le serveur lance adb avec `ADB_MDNS=0 ADB_MDNS_OPENSCREEN=0` (sinon alerte du pare-feu).
- Test Windows : VM VirtualBox Windows 10 (identifiants dans `CLAUDE.local.md`, non suivi) ; téléphone virtuel :
  AVD `kittel` (API 30 x86_64, traduction ARM) → dans la VM `adb connect 10.0.2.2:5555`
  (NAT « localhost reachable » activé). Arrêter d'abord `systemctl --user stop kitcontrol` et
  `adb kill-server` côté Linux, sinon le serveur Linux prend l'émulateur.
- APK : `packaging/android/build-apk.sh` (NDK 27.2.12479018, aapt2, sans Gradle ni Java
  dans l'appli). Signé avec `packaging/android/kitcontrol.keystore` (hors du dépôt ; secret
  `ANDROID_KEYSTORE_B64` sur GitHub) : garder cette clé, sinon les mises à jour exigent une désinstallation.
- Release : `git tag vX.Y.Z && git push origin vX.Y.Z` → `.github/workflows/release.yml` construit
  tout (Ubuntu 22.04 + conteneur Arch) et publie la release GitHub.
- Version : `[workspace.package] version` dans `Cargo.toml` + `versionName`/`versionCode`
  dans `crates/android/AndroidManifest.xml` + `pkgver` du PKGBUILD.

## Mise en page du téléphone

- Calcul commun : `kitcontrol_common::disposition` (téléphone et aperçu des réglages), testé.
- Référence 640×360 points (portrait 360×640). Petit écran : `pixels_per_point` réduit pour
  tout faire tenir ; grand écran : densité d'Android conservée (plus de place).
- Grille : `colonnes_boutons` × `rangees_boutons` (0 = auto, ~112 pt par rangée).
  Surplus : place libre à gauche (sous les specs, ou sous le lecteur de musique qui remonte),
  puis pages suivantes qu'on fait glisser horizontalement (points de pagination).
- Tester d'autres tailles : `apercu <url> 1100x420`.

## Lecteur de musique

- `playerctl -a` : le lecteur qui joue est affiché et piloté (⏮ ⏯ ⏭ via `-p`).
- Pochette : `mpris:artUrl` (file://, http(s), data:) → `/api/pochette?t=<px>` (seule la
  pochette en cours est servie), module `pochette.rs`.
- Textes trop longs (titre, artiste, libellés) : défilement (`defiler` dans l'appli).

## Autres écritures

`kitcontrol_common::polices` : les polices système (Android `/system/fonts`, Linux
`/usr/share/fonts/noto*`, Windows) sont chargées à la demande, seulement pour les écritures
présentes. egui ne fait pas la mise en forme complexe : l'arabe/hébreu s'affichent
lettre à lettre de gauche à droite, les ligatures indiennes sont approximatives.

## Contraintes

- **Polices egui** (téléphone et réglages) : pas de sélecteurs de variante (FE0F,
  retirés par `nettoyer`), et certains glyphes manquent (🎙, 🎛, ▲▼, ↓↑) → vérifier
  avec l'aperçu ; préférer ⬆⬇ ou une icône SVG.
- **Android** : la mise en page n'utilise que `content_rect` (`zone_utile`), pas la surface entière
  que recouvre la barre de navigation à l'écran. `minSdk`/`targetSdk` 23, armv7, GLES 3.0. Pas de code Java
  (`hasCode=false`). Rotation pilotée par `user_rotation` via adb.
- Les `.deb`/`.rpm` sont construits sur Arch : la glibc requise est celle d'Arch
  (récente). Pour des distributions anciennes, construire dans un conteneur.
- Éviter `pkill -f <motif>` depuis un shell dont la ligne de commande contient le
  motif ; utiliser `fuser -k <port>/tcp`.
