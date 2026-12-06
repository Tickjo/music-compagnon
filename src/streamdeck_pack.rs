//! Le plugin Stream Deck est embarqué dans l'exécutable (comme l'extension Brave) : le tuto le copie dans le dossier des
//! plugins du logiciel Elgato (`%APPDATA%\\Elgato\\StreamDeck\\Plugins\\com.musiccompagnon.deck.sdPlugin`).

use std::path::{Path, PathBuf};

/// Nom du dossier du plugin : doit être égal à l'UUID du manifeste, suffixé `.sdPlugin`.
pub const PLUGIN_DIR: &str = "com.musiccompagnon.deck.sdPlugin";

const FILES: &[(&str, &[u8])] = &[
    ("bin/plugin.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/bin/plugin.js")),
    ("imgs/category.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/category.png")),
    ("imgs/category@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/category@2x.png")),
    ("imgs/feature.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/feature.png")),
    ("imgs/feature@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/feature@2x.png")),
    ("imgs/feature_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/feature_key.png")),
    ("imgs/feature_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/feature_key@2x.png")),
    ("imgs/next.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/next.png")),
    ("imgs/next@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/next@2x.png")),
    ("imgs/next_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/next_key.png")),
    ("imgs/next_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/next_key@2x.png")),
    ("imgs/nowplaying.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/nowplaying.png")),
    ("imgs/nowplaying@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/nowplaying@2x.png")),
    ("imgs/nowplaying_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/nowplaying_key.png")),
    ("imgs/nowplaying_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/nowplaying_key@2x.png")),
    ("imgs/playpause.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playpause.png")),
    ("imgs/playpause@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playpause@2x.png")),
    ("imgs/playpause_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playpause_key.png")),
    ("imgs/playpause_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playpause_key@2x.png")),
    ("imgs/plugin.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/plugin.png")),
    ("imgs/plugin@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/plugin@2x.png")),
    ("imgs/previous.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/previous.png")),
    ("imgs/previous@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/previous@2x.png")),
    ("imgs/previous_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/previous_key.png")),
    ("imgs/previous_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/previous_key@2x.png")),
    ("imgs/voldown.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/voldown.png")),
    ("imgs/voldown@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/voldown@2x.png")),
    ("imgs/voldown_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/voldown_key.png")),
    ("imgs/voldown_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/voldown_key@2x.png")),
    ("imgs/volup.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/volup.png")),
    ("imgs/volup@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/volup@2x.png")),
    ("imgs/volup_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/volup_key.png")),
    ("imgs/volup_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/volup_key@2x.png")),
    ("imgs/platform.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/platform.png")),
    ("imgs/platform@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/platform@2x.png")),
    ("imgs/platform_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/platform_key.png")),
    ("imgs/platform_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/platform_key@2x.png")),
    ("imgs/overlayopt.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopt.png")),
    ("imgs/overlayopt@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopt@2x.png")),
    ("imgs/overlayopt_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopt_key.png")),
    ("imgs/overlayopt_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopt_key@2x.png")),
    ("imgs/overlaysize.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaysize.png")),
    ("imgs/overlaysize@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaysize@2x.png")),
    ("imgs/overlaysize_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaysize_key.png")),
    ("imgs/overlaysize_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaysize_key@2x.png")),
    ("imgs/overlayopacity.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopacity.png")),
    ("imgs/overlayopacity@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopacity@2x.png")),
    ("imgs/overlayopacity_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopacity_key.png")),
    ("imgs/overlayopacity_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlayopacity_key@2x.png")),
    ("imgs/overlaystyle.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaystyle.png")),
    ("imgs/overlaystyle@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaystyle@2x.png")),
    ("imgs/overlaystyle_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaystyle_key.png")),
    ("imgs/overlaystyle_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaystyle_key@2x.png")),
    ("imgs/overlaymove.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaymove.png")),
    ("imgs/overlaymove@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaymove@2x.png")),
    ("imgs/overlaymove_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaymove_key.png")),
    ("imgs/overlaymove_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/overlaymove_key@2x.png")),
    ("imgs/playlists.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playlists.png")),
    ("imgs/playlists@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playlists@2x.png")),
    ("imgs/playlists_key.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playlists_key.png")),
    ("imgs/playlists_key@2x.png", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/imgs/playlists_key@2x.png")),
    ("pi/settings.html", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/pi/settings.html")),
    ("lib/core.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/lib/core.js")),
    ("manifest.json", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/manifest.json")),
    ("node_modules/ws/LICENSE", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/LICENSE")),
    ("node_modules/ws/index.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/index.js")),
    ("node_modules/ws/lib/buffer-util.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/buffer-util.js")),
    ("node_modules/ws/lib/constants.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/constants.js")),
    ("node_modules/ws/lib/event-target.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/event-target.js")),
    ("node_modules/ws/lib/extension.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/extension.js")),
    ("node_modules/ws/lib/limiter.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/limiter.js")),
    ("node_modules/ws/lib/permessage-deflate.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/permessage-deflate.js")),
    ("node_modules/ws/lib/receiver.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/receiver.js")),
    ("node_modules/ws/lib/sender.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/sender.js")),
    ("node_modules/ws/lib/stream.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/stream.js")),
    ("node_modules/ws/lib/subprotocol.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/subprotocol.js")),
    ("node_modules/ws/lib/validation.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/validation.js")),
    ("node_modules/ws/lib/websocket-server.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/websocket-server.js")),
    ("node_modules/ws/lib/websocket.js", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/lib/websocket.js")),
    ("node_modules/ws/package.json", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/node_modules/ws/package.json")),
    ("package.json", include_bytes!("../streamdeck/com.musiccompagnon.deck.sdPlugin/package.json")),
];

/// Dossier des plugins du logiciel Stream Deck (Windows : `%APPDATA%\\Elgato\\StreamDeck\\Plugins`). Ne le crée pas.
pub fn plugins_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Elgato").join("StreamDeck").join("Plugins"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Le logiciel Stream Deck semble installé : son dossier `Elgato\StreamDeck` existe.
pub fn software_found(plugins: &Path) -> bool {
    plugins.parent().is_some_and(|p| p.is_dir())
}

/// Copie le plugin dans `<plugins>/com.musiccompagnon.deck.sdPlugin` (remplace une version précédente) et renvoie ce dossier.
pub fn install(plugins: &Path) -> std::io::Result<PathBuf> {
    let target = plugins.join(PLUGIN_DIR);
    if target.exists() {
        std::fs::remove_dir_all(&target)?; // version précédente : on repart d'un dossier propre
    }
    for (rel, bytes) in FILES {
        let path = target.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
    }
    Ok(target)
}

/// Version du plugin livré avec l'application (« 1.1.0 » pour le manifeste « 1.1.0.0 »).
pub fn bundled_version() -> String {
    let manifest = FILES.iter().find(|(n, _)| *n == "manifest.json").map_or(&b"{}"[..], |(_, c)| *c);
    let v = serde_json::from_slice::<serde_json::Value>(manifest).ok().and_then(|v| v.get("Version").and_then(|x| x.as_str().map(str::to_string))).unwrap_or_default();
    v.split('.').take(3).collect::<Vec<_>>().join(".")
}

/// Le plugin connecté est plus ancien que celui livré ? (`connected` : version annoncée, « 0.0.0 » = ancien plugin sans numéro.)
pub fn is_outdated(connected: Option<&str>, bundled: &str) -> bool {
    connected.is_some_and(|v| !bundled.is_empty() && crate::update::is_newer(bundled, v))
}

/// Le plugin est déjà déposé dans ce dossier de plugins.
pub fn is_installed(plugins: &Path) -> bool {
    plugins.join(PLUGIN_DIR).join("manifest.json").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_writes_a_complete_plugin_and_is_repeatable() {
        let d = std::env::temp_dir().join(format!("sd-pack-{}", crate::config::random_token(6)));
        let plugins = d.join("Elgato").join("StreamDeck").join("Plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        assert!(software_found(&plugins) && !is_installed(&plugins));
        let dir = install(&plugins).unwrap();
        assert_eq!(dir.file_name().unwrap(), PLUGIN_DIR);
        assert!(is_installed(&plugins));
        let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(format!("{}.sdPlugin", m["UUID"].as_str().unwrap()), PLUGIN_DIR);
        // tout ce que le manifeste référence est là (code, icônes @1x/@2x), et la dépendance « ws » aussi
        assert!(dir.join(m["CodePath"].as_str().unwrap()).is_file());
        for p in ["lib/core.js", "node_modules/ws/index.js", "node_modules/ws/package.json", "node_modules/ws/lib/websocket.js"] {
            assert!(dir.join(p).is_file(), "{p} manquant");
        }
        for a in m["Actions"].as_array().unwrap() {
            // image par défaut de la touche et page de l'inspecteur de propriétés
            assert!(dir.join(format!("{}.png", a["States"][0]["Image"].as_str().unwrap())).is_file());
            if let Some(pi) = a["PropertyInspectorPath"].as_str() {
                assert!(dir.join(pi).is_file(), "{pi}");
            }
            {
                let key = "Icon";
                let base = a[key].as_str().unwrap();
                assert!(dir.join(format!("{base}.png")).is_file() && dir.join(format!("{base}@2x.png")).is_file(), "{base}");
            }
        }
        // réinstallation : remplace sans erreur et supprime les fichiers obsolètes
        std::fs::write(dir.join("vieux.txt"), "x").unwrap();
        install(&plugins).unwrap();
        assert!(!dir.join("vieux.txt").exists() && is_installed(&plugins));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn plugin_version_is_announced_and_detects_old_plugins() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("streamdeck").join(PLUGIN_DIR);
        let core = std::fs::read_to_string(root.join("lib/core.js")).unwrap();
        let v = bundled_version();
        assert!(!v.is_empty() && v.split('.').count() == 3, "{v}");
        assert!(core.contains(&format!("const PLUGIN_VERSION = '{v}';")), "core.js doit annoncer {v}");
        assert!(core.contains("version: PLUGIN_VERSION"));
        assert!(is_outdated(Some("0.0.0"), &v), "plugin sans numéro = ancien");
        assert!(is_outdated(Some("1.0.0"), &v));
        assert!(!is_outdated(Some(&v), &v));
        assert!(!is_outdated(None, &v), "rien de connecté");
    }

    #[test]
    fn embedded_plugin_matches_the_sources_on_disk() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("streamdeck").join(PLUGIN_DIR);
        for (rel, bytes) in FILES {
            assert_eq!(std::fs::read(root.join(rel)).unwrap(), *bytes, "{rel}");
        }
    }
}
