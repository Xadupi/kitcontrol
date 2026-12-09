# KitControl

Transforme un vieux téléphone Android branché en USB en écran de contrôle du PC :
specs en direct (CPU, RAM, disque, batterie, réseau, GPU), lecteur de musique et grille
de boutons qui lancent des commandes sur le PC (applis, volume, verrouillage, OBS…).

Tout est en Rust ; le téléphone parle au PC par `adb reverse`, sans réseau ni compte.

## Installation

Téléchargez la dernière version dans [Releases](../../releases) :

| Système | Fichier |
|---|---|
| Windows 10/11 (64 bits) | `kitcontrol-<version>-setup.exe` (ou le `.zip` portable) |
| Debian / Ubuntu | `kitcontrol_<version>-1_amd64.deb` |
| Fedora | `kitcontrol-<version>-1.x86_64.rpm` |
| Arch Linux | `kitcontrol-<version>-1-x86_64.pkg.tar.zst` |

Puis :

1. Sur le téléphone (Android 6.0 ou plus récent), activez les **options pour les
   développeurs** et le **débogage USB**, et branchez-le au PC.
2. Ouvrez **KitControl** (réglages) sur le PC et acceptez l'autorisation de débogage
   sur le téléphone : l'appli s'y installe et s'ouvre toute seule.
3. Configurez boutons, specs et couleurs : les changements s'affichent en direct sur le téléphone.

`adb` est fourni avec la version Windows ; sous Linux, il vient du paquet `android-tools`
(ou `adb`).

## Construire

```bash
packaging/build-all.sh            # tout, dans dist/
packaging/build-all.sh linux      # paquets Linux + APK
packaging/build-all.sh windows    # installeur Windows + APK
```

Besoins : Rust, Android SDK/NDK, mingw-w64, NSIS, 7z, rsvg-convert, Python (Pillow).
L'APK est signé avec `packaging/android/kitcontrol.keystore`, absent du dépôt.

## Licence

MIT
