//! Configuration persistante.
//!
//! - `bridge.json` : MÊME fichier et MÊME format que l'ancien bridge Node (`{ port, token }`) afin que le mod
//!   Minecraft et l'extension continuent de fonctionner sans changement.
//! - `compagnon.json` : réglages propres à Music Compagnon (interrupteurs, Discord, démarrage). Sauvegardé à chaque changement.
//!
//! Les jetons ne sont jamais écrits dans les journaux.

use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_BRIDGE_PORT: u16 = 47653;
/// Valeur de `setup_step` quand l'assistant de première installation est terminé.
pub const SETUP_DONE: u8 = 100;
/// Navigateurs proposés (identifiants de `Settings::browser`, qui sont aussi le schéma de leur page des extensions) et leur nom.
pub const BROWSERS: [(&str, &str); 4] = [("brave", "Brave"), ("chrome", "Chrome"), ("edge", "Edge"), ("opera", "Opera")];
/// Application Discord de l'ancien projet (identifiant public, pas un secret).
pub const DEFAULT_DISCORD_CLIENT_ID: &str = "1504423968210161734";
/// Applications Discord (identifiants publics) des autres plateformes : leur NOM est celui qu'affiche Discord (« Écoute Spotify »…).
pub const DEFAULT_DISCORD_CLIENT_ID_SPOTIFY: &str = "1572584915520716850";
pub const DEFAULT_DISCORD_CLIENT_ID_YOUTUBE: &str = "1572724079423787198";
pub const DEFAULT_DISCORD_CLIENT_ID_TWITCH: &str = "1572724280112980119";
/// « Fichier local » : pas d'application Discord dédiée au projet ; l'identifiant de Deezer sert de repli (le statut affiche alors
/// « Deezer »). L'utilisateur peut y mettre sa propre application (nom libre) dans les réglages Discord.
pub const DEFAULT_DISCORD_CLIENT_ID_LOCAL: &str = DEFAULT_DISCORD_CLIENT_ID;

pub fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("MUSIC_OVERLAY_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".music-overlay")
}

pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Comparaison à temps constant.
pub fn safe_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeConfig {
    pub port: u16,
    pub token: String,
}

/// Ce que l'on coche dans « Plateformes musicales » : les plateformes, avec Spotify en deux versions qui s'excluent (la page web lue
/// par l'extension, ou l'application Spotify suivie par le compte, qui demande Premium). Les deux sont la même source `Platform::Spotify`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Deezer,
    SpotifyWeb,
    SpotifyApp,
    Youtube,
    Twitch,
    Local,
}

impl Choice {
    pub const ALL: [Choice; 6] = [Choice::Deezer, Choice::SpotifyWeb, Choice::SpotifyApp, Choice::Youtube, Choice::Twitch, Choice::Local];

    /// Identifiant échangé avec le Stream Deck et les raccourcis (« spotify » désigne la version web, comme avant).
    pub fn id(self) -> &'static str {
        match self {
            Choice::SpotifyApp => "spotify_app",
            other => other.platform().id(),
        }
    }

    pub fn from_id(id: &str) -> Option<Choice> {
        Choice::ALL.into_iter().find(|c| c.id() == id)
    }

    pub fn platform(self) -> Platform {
        match self {
            Choice::Deezer => Platform::Deezer,
            Choice::SpotifyWeb | Choice::SpotifyApp => Platform::Spotify,
            Choice::Youtube => Platform::Youtube,
            Choice::Twitch => Platform::Twitch,
            Choice::Local => Platform::Local,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Choice::SpotifyWeb => "Spotify web",
            Choice::SpotifyApp => crate::i18n::ts("Spotify appli"),
            other => other.platform().label(),
        }
    }

    /// Se sert-il de l'extension du navigateur ?
    pub fn needs_extension(self) -> bool {
        !matches!(self, Choice::SpotifyApp | Choice::Local)
    }

    pub fn is_on(self, s: &Settings) -> bool {
        s.platform_allowed(self.platform())
            && match self {
                Choice::SpotifyWeb => !s.spotify_official,
                Choice::SpotifyApp => s.spotify_official,
                _ => true,
            }
    }
}

/// Plateforme musicale utilisée comme source par TOUTES les intégrations (overlay, barre des tâches, Discord, Minecraft).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    #[default]
    Deezer,
    Spotify,
    Youtube,
    Twitch,
    /// Fichiers audio de l'ordinateur, lus par le lecteur intégré (voir `crate::local`).
    Local,
}

impl Platform {
    pub const ALL: [Platform; 5] = [Platform::Deezer, Platform::Spotify, Platform::Youtube, Platform::Twitch, Platform::Local];

    /// Identifiant échangé avec l'extension et le mod (champ `provider` des états).
    pub fn id(self) -> &'static str {
        match self {
            Platform::Deezer => "deezer",
            Platform::Spotify => "spotify",
            Platform::Youtube => "youtube",
            Platform::Twitch => "twitch",
            Platform::Local => "local",
        }
    }

    pub fn from_id(id: &str) -> Option<Platform> {
        Platform::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Platform::Deezer => "Deezer",
            Platform::Spotify => "Spotify",
            Platform::Youtube => "YouTube",
            Platform::Twitch => "Twitch",
            Platform::Local => crate::i18n::ts("Fichier local"),
        }
    }

    /// Identifiant d'application Discord par défaut de la plateforme.
    pub fn default_discord_id(self) -> &'static str {
        match self {
            Platform::Deezer => DEFAULT_DISCORD_CLIENT_ID,
            Platform::Spotify => DEFAULT_DISCORD_CLIENT_ID_SPOTIFY,
            Platform::Youtube => DEFAULT_DISCORD_CLIENT_ID_YOUTUBE,
            Platform::Twitch => DEFAULT_DISCORD_CLIENT_ID_TWITCH,
            Platform::Local => DEFAULT_DISCORD_CLIENT_ID_LOCAL,
        }
    }

    /// Plateforme d'un état musical (champ `provider`) ; un état sans ce champ vient d'une ancienne extension : Deezer.
    pub fn of_state(state: &serde_json::Value) -> Platform {
        match state.get("provider").and_then(serde_json::Value::as_str) {
            Some("spotify") => Platform::Spotify,
            Some("youtube") => Platform::Youtube,
            Some("twitch") => Platform::Twitch,
            Some("local") => Platform::Local,
            _ => Platform::Deezer,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Plateforme PRÉFÉRÉE : affichée quand plusieurs plateformes sont actives mais qu'aucune ne joue. Quand plusieurs jouent, la
    /// dernière lancée est la source (voir `state::Hub`). Sauvegardée, conservée au redémarrage.
    pub platform: Platform,
    /// Plateformes activées : plusieurs peuvent l'être en même temps (au moins une). Désactivée = absente partout : états
    /// ignorés, extension et mod prévenus, jamais choisie comme source.
    pub deezer_enabled: bool,
    pub spotify_enabled: bool,
    /// Interrupteurs des fonctionnalités (sauvegardés à chaque changement).
    pub discord_enabled: bool,
    pub minecraft_enabled: bool,
    /// Au lancement de l'application, démarrer automatiquement les services activés.
    pub autostart_services: bool,
    /// Lancer Music Compagnon à l'ouverture de session Windows.
    pub launch_with_windows: bool,
    /// Vérifier automatiquement si une mise à jour est publiée (annonce signée par l'éditeur).
    pub check_updates: bool,
    /// Notification Windows quand une mise à jour est détectée par la vérification automatique.
    pub notify_updates: bool,
    /// Dossier où l'extension a été déposée (pour la mettre à jour quand l'application change de version).
    pub extension_dir: Option<String>,
    /// Identifiant d'application Discord de Deezer (l'application principale).
    pub discord_client_id: String,
    /// Identifiants d'application Discord de Spotify, YouTube et Twitch : Discord affiche le NOM de l'application (« Écoute
    /// <nom> »), l'application suit donc la plateforme en cours. Valeurs par défaut fournies ; vide = valeur par défaut.
    pub discord_client_id_spotify: String,
    pub discord_client_id_youtube: String,
    pub discord_client_id_twitch: String,
    pub discord_client_id_local: String,
    /// Type d'activité Discord : 2 = « Listening ». Voir le README (l'ancienne bibliothèque ignorait ce champ ;
    /// mettre 0 pour retrouver « Playing »).
    pub discord_activity_type: u8,
    /// Type d'activité propre à une plateforme (0 Joue à, 2 Écoute, 3 Regarde) ; absent = `discord_activity_type`.
    pub discord_activity_types: std::collections::BTreeMap<String, u8>,
    /// Pendant une pause, garder le statut (« en pause ») au lieu de le retirer après quelques secondes.
    pub discord_show_paused: bool,
    /// Textes des lignes du statut Discord (variables {title} {artist} {album} {service} {lyric}).
    pub discord_lines: crate::discord::LineTemplates,
    /// Raccourcis clavier globaux : identifiant d'action → « Ctrl+Alt+P ». Vide par défaut (aucun raccourci).
    pub hotkeys: std::collections::BTreeMap<String, String>,
    /// Pas du volume pour les raccourcis (en %).
    pub hotkey_volume_step: u8,
    /// Overlay musical permanent (fenêtre indépendante au-dessus des autres applications). Indépendant de l'overlay Minecraft.
    pub overlay_enabled: bool,
    /// Apparence et comportement de l'overlay (mêmes réglages que le mod Minecraft).
    pub overlay: OverlayConfig,
    /// Couleur du thème de l'application elle-même (mêmes préréglages que l'overlay Minecraft).
    pub theme_color: ColorPreset,
    /// Teinte 0..1 utilisée par le préréglage « Personnalisée » du thème.
    pub theme_hue: f32,
    /// Type de couleur de l'application : unie (`theme_color`), dégradé (`theme_color` → `theme_color2`) ou pochette en cours.
    /// Dernière version dont les nouveautés ont été montrées (vide = jamais ; sert à afficher « Quoi de neuf » après une mise à jour).
    pub last_seen_version: String,
    /// Fond de la fenêtre : pochette en cours agrandie et floutée, assombrie.
    pub theme_blur: bool,
    /// Historique d'écoute local (voir `history`).
    pub history_enabled: bool,
    /// Langue de l'interface choisie (None = pas encore choisie : langue de l'installateur, sinon celle du système, sinon français).
    pub language: Option<crate::i18n::Lang>,
    pub theme_mode: ColorMode,
    pub theme_color2: ColorPreset,
    pub theme_hue2: f32,
    pub theme_gradient_dir: GradientDir,
    /// Fermer la fenêtre garde l'application active en arrière-plan (icône dans la zone de notification de Windows).
    pub run_in_background: bool,
    /// Intégration multimédia native de Windows (SMTC) + titre de la fenêtre dans la barre des tâches.
    pub taskbar_enabled: bool,
    /// Panneau de contrôle dans la barre des tâches (actif avec `taskbar_enabled`).
    pub taskbar: TaskbarConfig,
    pub youtube_enabled: bool,
    pub twitch_enabled: bool,
    /// Plateforme « Fichier local » : le lecteur intégré joue les dossiers choisis.
    pub local_enabled: bool,
    /// Téléphone PhoneBox : publie la musique à Windows (comme le panneau de la barre des tâches) pour qu'il la lise.
    #[serde(default)]
    pub phonebox_enabled: bool,
    /// Overlay pour les streams : page web locale utilisable comme source navigateur dans OBS.
    pub stream_enabled: bool,
    /// Port de cette page (127.0.0.1 uniquement).
    pub stream_port: u16,
    /// Apparence de cette page (réglée dans l'appli : la page la relit toute seule, rien à modifier dans l'adresse d'OBS).
    pub stream_style: StreamStyle,
    /// Spotify officiel (connexion par compte) : lecture via l'API Spotify, sans la page web.
    pub spotify_official: bool,
    /// Client ID de l'application Spotify créée par l'utilisateur (public, pas un secret).
    pub spotify_client_id: String,
    /// Assistant de première installation : écran en cours, ou `SETUP_DONE`.
    pub setup_step: u8,
    /// Navigateur où se trouve l'extension (voir `BROWSERS`) ; vide : pas encore indiqué.
    pub browser: String,
    /// Version de l'apparence appliquée aux réglages (voir `DESIGN`) ; 0 dans les fichiers d'avant.
    #[serde(default)]
    pub design: u8,
}

/// Apparence « Studio ».
const DESIGN: u8 = 2;

impl Settings {
    /// Ramène les valeurs numériques dans leurs plages (fichier édité à la main, ancienne version…).
    pub fn sanitized(mut self) -> Self {
        self.overlay = self.overlay.sanitized();
        self.taskbar = self.taskbar.sanitized();
        self.theme_hue = clamp_unit(self.theme_hue, 0.75);
        // Nouvelle apparence : le violet d'origine, jamais modifié, devient bleu (une seule fois).
        if self.design < DESIGN {
            if self.theme_color == ColorPreset::Violet && self.theme_mode == ColorMode::Solid {
                self.theme_color = ColorPreset::Blue;
            }
            self.design = DESIGN;
        }
        self.theme_hue2 = clamp_unit(self.theme_hue2, 0.9);
        if self.theme_mode == ColorMode::Rainbow {
            self.theme_mode = ColorMode::Solid; // pas d'arc-en-ciel pour la fenêtre de l'application
        }
        self.stream_style = std::mem::take(&mut self.stream_style).sanitized();
        self.spotify_client_id = self.spotify_client_id.trim().chars().take(64).collect();
        if self.stream_port < 1024 {
            self.stream_port = crate::stream::DEFAULT_PORT;
        }
        crate::hotkeys::sanitize(&mut self.hotkeys);
        self.hotkey_volume_step = self.hotkey_volume_step.clamp(1, 25);
        self.discord_lines = std::mem::take(&mut self.discord_lines).sanitized();
        // Un identifiant vide ou invalide (fichier d'une ancienne version, saisie effacée) reprend la valeur par défaut.
        for p in Platform::ALL {
            let id = match p {
                Platform::Deezer => &mut self.discord_client_id,
                Platform::Spotify => &mut self.discord_client_id_spotify,
                Platform::Youtube => &mut self.discord_client_id_youtube,
                Platform::Twitch => &mut self.discord_client_id_twitch,
                Platform::Local => &mut self.discord_client_id_local,
            };
            *id = id.trim().to_string();
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                *id = p.default_discord_id().to_string();
            }
        }
        if !BROWSERS.iter().any(|(id, _)| *id == self.browser) {
            self.browser.clear();
        }
        // Au moins une plateforme active ; la préférée est toujours l'une d'elles.
        if !Platform::ALL.iter().any(|p| self.platform_allowed(*p)) {
            self.deezer_enabled = true;
        }
        if !self.platform_allowed(self.platform) {
            self.platform = self.active_platforms()[0];
        }
        self
    }
}

/// Apparence de l'overlay pour les streams (page web pour OBS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamStyle {
    pub cover: bool,
    pub lyrics: bool,
    pub bar: bool,
    /// Teinte de la barre et du nom du service tirée de la pochette.
    pub accent: bool,
    /// Couleur fixe `rrggbb` (remplace celle de la pochette) ; vide = pas de couleur fixe.
    pub color: String,
    /// Échelle de la carte (1 = taille normale).
    pub size: f32,
    /// Opacité du fond de la carte, de 0 à 1.
    pub bg: f32,
    pub align_right: bool,
    /// Carte visible même quand aucune musique ne joue.
    pub always: bool,
}

impl Default for StreamStyle {
    fn default() -> Self {
        StreamStyle { cover: true, lyrics: true, bar: true, accent: true, color: String::new(), size: 1.0, bg: 0.55, align_right: false, always: false }
    }
}

impl StreamStyle {
    pub fn sanitized(mut self) -> Self {
        let num = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.size = num(self.size, 0.4, 4.0, 1.0);
        self.bg = num(self.bg, 0.0, 1.0, 0.55);
        let c = self.color.trim().trim_start_matches('#').to_ascii_lowercase();
        self.color = if c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()) { c } else { String::new() };
        self
    }
}

fn clamp_unit(v: f32, default: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { default }
}

/// Préréglages de couleur d'accent : les mêmes que dans le mod Minecraft (`ColorPreset.java`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ColorPreset {
    #[default]
    Violet,
    Blue,
    Cyan,
    Green,
    Yellow,
    Orange,
    Red,
    Pink,
    White,
    Custom,
}

impl ColorPreset {
    pub const ALL: [ColorPreset; 10] = [
        Self::Violet,
        Self::Blue,
        Self::Cyan,
        Self::Green,
        Self::Yellow,
        Self::Orange,
        Self::Red,
        Self::Pink,
        Self::White,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Violet => crate::i18n::ts("Violet"),
            Self::Blue => crate::i18n::ts("Bleu"),
            Self::Cyan => crate::i18n::ts("Cyan"),
            Self::Green => crate::i18n::ts("Vert"),
            Self::Yellow => crate::i18n::ts("Jaune"),
            Self::Orange => crate::i18n::ts("Orange"),
            Self::Red => crate::i18n::ts("Rouge"),
            Self::Pink => crate::i18n::ts("Rose"),
            Self::White => crate::i18n::ts("Blanc"),
            Self::Custom => crate::i18n::ts("Personnalisée"),
        }
    }

    /// Couleur d'accent RGB. `Custom` : teinte `hue` (0..1), saturation 0,78, luminosité 1 (comme `Color.HSBtoRGB` de Java).
    pub fn accent(self, hue: f32) -> [u8; 3] {
        let rgb = |v: u32| [(v >> 16) as u8, (v >> 8) as u8, v as u8];
        match self {
            Self::Violet => rgb(0xA238FF),
            Self::Blue => rgb(0x3B82F6),
            Self::Cyan => rgb(0x06B6D4),
            Self::Green => rgb(0x22C55E),
            Self::Yellow => rgb(0xFACC15),
            Self::Orange => rgb(0xFB923C),
            Self::Red => rgb(0xEF4444),
            Self::Pink => rgb(0xEC4899),
            Self::White => rgb(0xE5E7EB),
            Self::Custom => hsb_to_rgb(clamp_unit(hue, 0.75), 0.78, 1.0),
        }
    }
}

/// Même algorithme que `java.awt.Color.HSBtoRGB` (arrondi compris).
pub fn hsb_to_rgb(hue: f32, saturation: f32, brightness: f32) -> [u8; 3] {
    let to = |x: f32| (x * 255.0 + 0.5) as u8;
    if saturation == 0.0 {
        let v = to(brightness);
        return [v, v, v];
    }
    let h = (hue - hue.floor()) * 6.0;
    let f = h - h.floor();
    let p = brightness * (1.0 - saturation);
    let q = brightness * (1.0 - saturation * f);
    let t = brightness * (1.0 - saturation * (1.0 - f));
    let (r, g, b) = match h as i32 {
        0 => (brightness, t, p),
        1 => (q, brightness, p),
        2 => (p, brightness, t),
        3 => (p, q, brightness),
        4 => (t, p, brightness),
        _ => (brightness, p, q),
    };
    [to(r), to(g), to(b)]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OverlayPosition {
    TopLeft,
    TopCenter,
    #[default]
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
    Custom,
}

impl OverlayPosition {
    pub const ALL: [OverlayPosition; 7] =
        [Self::TopLeft, Self::TopCenter, Self::TopRight, Self::BottomLeft, Self::BottomCenter, Self::BottomRight, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => crate::i18n::ts("Haut gauche"),
            Self::TopCenter => crate::i18n::ts("Haut centre"),
            Self::TopRight => crate::i18n::ts("Haut droite"),
            Self::BottomLeft => crate::i18n::ts("Bas gauche"),
            Self::BottomCenter => crate::i18n::ts("Bas centre"),
            Self::BottomRight => crate::i18n::ts("Bas droite"),
            Self::Custom => crate::i18n::ts("Libre"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OverlayStyle {
    Compact,
    Minimal,
    #[default]
    Classic,
    Extended,
    Modern,
}

/// Type de couleur de l'overlay Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    /// Une seule couleur d'accent (comportement historique).
    #[default]
    Solid,
    /// Dégradé entre deux couleurs, de haut en bas ou de gauche à droite.
    Gradient,
    /// Arc-en-ciel qui tourne.
    Rainbow,
    /// Couleur d'accent tirée de la pochette du morceau en cours.
    Cover,
}

impl ColorMode {
    pub const ALL: [ColorMode; 4] = [Self::Solid, Self::Gradient, Self::Rainbow, Self::Cover];

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => crate::i18n::ts("Couleur unie"),
            Self::Gradient => crate::i18n::ts("Dégradé de couleur"),
            Self::Rainbow => crate::i18n::ts("Arc en ciel"),
            Self::Cover => crate::i18n::ts("Couleur de la pochette"),
        }
    }
}

/// Sens du dégradé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GradientDir {
    /// Première couleur en haut, seconde en bas.
    #[default]
    Vertical,
    /// Première couleur à gauche, seconde à droite.
    Horizontal,
}

impl GradientDir {
    pub const ALL: [GradientDir; 2] = [Self::Vertical, Self::Horizontal];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vertical => crate::i18n::ts("Haut / bas"),
            Self::Horizontal => crate::i18n::ts("Gauche / droite"),
        }
    }
}

impl OverlayStyle {
    pub const ALL: [OverlayStyle; 5] = [Self::Compact, Self::Minimal, Self::Classic, Self::Extended, Self::Modern];

    /// Identifiant stable échangé avec le Stream Deck.
    pub fn id(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Minimal => "minimal",
            Self::Classic => "classic",
            Self::Extended => "extended",
            Self::Modern => "modern",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => crate::i18n::ts("Compact"),
            Self::Minimal => crate::i18n::ts("Minimaliste"),
            Self::Classic => crate::i18n::ts("Classique"),
            Self::Extended => crate::i18n::ts("Étendu"),
            Self::Modern => crate::i18n::ts("Moderne"),
        }
    }
}

/// Réglages de l'overlay Windows : mêmes champs, mêmes plages et mêmes valeurs par défaut que `ModConfig.java`
/// (sauf `clickable`, propre à Windows, et `showInMenus`, sans objet hors de Minecraft).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    pub position: OverlayPosition,
    /// Position libre (`position == Custom`) : fraction de l'espace libre de l'écran principal (0 = gauche/haut, 1 = droite/bas).
    pub pos_x: f32,
    pub pos_y: f32,
    pub style: OverlayStyle,
    pub color: ColorPreset,
    pub custom_hue: f32,
    /// Type de couleur : unie (`color`), dégradé (`color` → `color2`) ou arc-en-ciel.
    pub color_mode: ColorMode,
    /// Seconde couleur du dégradé.
    pub color2: ColorPreset,
    pub custom_hue2: f32,
    pub gradient_dir: GradientDir,
    /// Accent de la pochette en cours (calculé à l'exécution, jamais enregistré).
    #[serde(skip)]
    pub cover_accent: Option<[u8; 3]>,
    /// 0,6 – 2,0.
    pub scale: f32,
    /// 0,2 – 1,0.
    pub opacity: f32,
    pub animations: bool,
    pub only_when_playing: bool,
    pub show_cover: bool,
    pub show_title: bool,
    pub show_artist: bool,
    pub show_album: bool,
    pub show_progress: bool,
    pub show_buttons: bool,
    pub show_service: bool,
    /// Ligne de paroles en cours sous le lecteur (si des paroles synchronisées existent).
    pub show_lyrics: bool,
    /// Visualiseur audio : barres animées au bas du panneau (analyse du son joué par l'ordinateur).
    pub show_visualizer: bool,
    pub visualizer_style: VizStyle,
    /// Visualiseur dessiné sur la bande de paroles (sinon au-dessus d'elle).
    pub visualizer_on_lyrics: bool,
    /// Les boutons de l'overlay réagissent à la souris. Par défaut les clics le traversent (il ne gêne ni jeu ni application).
    pub clickable: bool,
    /// Glisser l'overlay à tout moment en maintenant le clic gauche dessus (il capte alors les clics sur son panneau).
    pub drag_anywhere: bool,
    /// Police de l'overlay : nom de la famille installée ; vide = police par défaut de l'application.
    pub font: String,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            position: OverlayPosition::TopRight,
            pos_x: 1.0,
            pos_y: 0.0,
            style: OverlayStyle::Classic,
            color: ColorPreset::Violet,
            custom_hue: 0.75,
            color_mode: ColorMode::Solid,
            color2: ColorPreset::Pink,
            custom_hue2: 0.9,
            gradient_dir: GradientDir::Vertical,
            cover_accent: None,
            scale: 1.0,
            opacity: 0.92,
            animations: true,
            only_when_playing: false,
            show_cover: true,
            show_title: true,
            show_artist: true,
            show_album: true,
            show_progress: true,
            show_buttons: true,
            show_service: true,
            show_lyrics: true,
            show_visualizer: false,
            visualizer_style: VizStyle::default(),
            visualizer_on_lyrics: false,
            clickable: true,
            drag_anywhere: true,
            font: String::new(),
        }
    }
}

impl OverlayConfig {
    pub fn sanitized(mut self) -> Self {
        self.pos_x = clamp_unit(self.pos_x, 1.0);
        self.pos_y = clamp_unit(self.pos_y, 0.0);
        self.custom_hue = clamp_unit(self.custom_hue, 0.75);
        self.custom_hue2 = clamp_unit(self.custom_hue2, 0.9);
        self.scale = if self.scale.is_finite() { self.scale.clamp(0.6, 2.0) } else { 1.0 };
        self.opacity = if self.opacity.is_finite() { self.opacity.clamp(0.2, 1.0) } else { 0.92 };
        self.font = self.font.trim().chars().take(120).collect();
        self
    }
}

/// Style du visualiseur audio (overlay et barre des tâches).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VizStyle {
    /// Barres qui montent du bas. (L'ancien style « points », retiré, s'ouvre comme celui-ci.)
    #[default]
    #[serde(alias = "dots")]
    Bars,
    /// Barres symétriques autour du milieu.
    Mirror,
    /// Courbe avec une aire translucide dessous.
    Wave,
    /// Colonnes de segments (type égaliseur à LED).
    Blocks,
}

impl VizStyle {
    pub const ALL: [VizStyle; 4] = [VizStyle::Bars, VizStyle::Mirror, VizStyle::Wave, VizStyle::Blocks];

    pub fn label(self) -> &'static str {
        match self {
            VizStyle::Bars => crate::i18n::ts("Barres"),
            VizStyle::Mirror => crate::i18n::ts("Miroir"),
            VizStyle::Wave => crate::i18n::ts("Courbe"),
            VizStyle::Blocks => crate::i18n::ts("Segments"),
        }
    }
}

/// Côté de la barre des tâches où se place le panneau de contrôle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarSide {
    /// À gauche (la place libre de la barre des tâches de Windows 11 aux icônes centrées).
    #[default]
    Left,
    /// À droite, juste avant la zone de notification.
    Right,
}

/// Effet de la molette au-dessus du panneau.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WheelVolume {
    #[default]
    Off,
    /// Volume de Windows.
    System,
    /// Volume du lecteur en cours.
    Player,
}

/// Où s'ouvre le menu déroulant du panneau.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FlyoutPosition {
    /// Juste au-dessus du panneau.
    #[default]
    Panel,
    BottomLeft,
    BottomCenter,
    BottomRight,
    TopLeft,
    TopCenter,
    TopRight,
}

impl FlyoutPosition {
    pub const ALL: [FlyoutPosition; 7] = [Self::Panel, Self::BottomLeft, Self::BottomCenter, Self::BottomRight, Self::TopLeft, Self::TopCenter, Self::TopRight];
}

/// Réglages du panneau de contrôle de la barre des tâches Windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    pub side: TaskbarSide,
    /// Distance au bord (côté choisi), en pixels à 100 % d'échelle : 0 – 1500.
    pub offset: u32,
    /// Écrans (nom Windows) dont la barre des tâches porte le panneau ; vide = écran principal.
    pub monitors: Vec<String>,
    /// Sans média, le panneau disparaît (sinon il reste, vide).
    pub hide_without_media: bool,
    /// Symbole « pause » sur la pochette quand la musique est en pause.
    pub pause_icon: bool,
    /// La largeur suit la longueur du titre, jusqu'à `max_width`.
    pub auto_size: bool,
    pub max_width: u32,
    /// Boutons précédent / lecture-pause / suivant.
    pub controls: bool,
    pub wheel: WheelVolume,
    /// Les textes trop longs défilent.
    pub marquee: bool,
    /// Vitesse de défilement, en pixels par seconde.
    pub marquee_speed: u32,
    /// Fine ligne de progression sous le panneau.
    pub show_progress: bool,
    /// Icône de la plateforme qui joue.
    pub player_icon: bool,
    /// Visualiseur audio à côté du panneau.
    pub show_visualizer: bool,
    pub visualizer_style: VizStyle,
    pub viz_side: TaskbarSide,
    pub viz_bars: u32,
    /// Barres symétriques autour du milieu.
    pub viz_centered: bool,
    /// Une ligne reste quand le volume est nul.
    pub viz_baseline: bool,
    /// Menu déroulant ouvert par un clic sur le panneau.
    pub flyout: bool,
    pub flyout_position: FlyoutPosition,
    pub flyout_ms: u32,
    /// Le menu reste ouvert jusqu'à un clic à l'extérieur.
    pub flyout_pinned: bool,
    pub flyout_shuffle: bool,
    /// Fond flouté (acrylique) du menu et du volet « À suivre ».
    pub acrylic: bool,
    /// Volet « À suivre » à chaque nouveau titre.
    pub next_up: bool,
    pub next_up_ms: u32,
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            side: TaskbarSide::Left,
            offset: 12,
            monitors: Vec::new(),
            hide_without_media: true,
            pause_icon: false,
            auto_size: false,
            max_width: 380,
            controls: true,
            wheel: WheelVolume::Off,
            marquee: false,
            marquee_speed: 20,
            show_progress: true,
            player_icon: false,
            show_visualizer: false,
            visualizer_style: VizStyle::default(),
            viz_side: TaskbarSide::Right,
            viz_bars: 12,
            viz_centered: false,
            viz_baseline: false,
            flyout: true,
            flyout_position: FlyoutPosition::Panel,
            flyout_ms: 3000,
            flyout_pinned: false,
            flyout_shuffle: true,
            acrylic: true,
            next_up: true,
            next_up_ms: 2000,
        }
    }
}

impl TaskbarConfig {
    pub fn sanitized(mut self) -> Self {
        self.offset = self.offset.min(1500);
        self.max_width = self.max_width.clamp(220, 600);
        self.marquee_speed = self.marquee_speed.clamp(5, 100);
        self.viz_bars = self.viz_bars.clamp(1, 20);
        self.flyout_ms = self.flyout_ms.clamp(500, 30_000);
        self.next_up_ms = self.next_up_ms.clamp(500, 15_000);
        self.monitors.truncate(8);
        self
    }
}

#[cfg(test)]
mod taskbar_config_tests {
    use super::*;

    #[test]
    fn old_settings_keep_their_values_and_get_the_new_defaults() {
        let t: TaskbarConfig = serde_json::from_str(r#"{"side":"right","offset":40,"show_progress":false,"show_visualizer":true}"#).unwrap();
        assert_eq!((t.side, t.offset, t.show_progress, t.show_visualizer), (TaskbarSide::Right, 40, false, true));
        assert_eq!((t.marquee_speed, t.flyout_ms, t.next_up_ms, t.hide_without_media, t.flyout), (20, 3000, 2000, true, true));
        let back: TaskbarConfig = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn out_of_range_values_are_brought_back() {
        let t = TaskbarConfig { viz_bars: 0, marquee_speed: 9999, max_width: 1, flyout_ms: 0, ..TaskbarConfig::default() }.sanitized();
        assert_eq!((t.viz_bars, t.marquee_speed, t.max_width, t.flyout_ms), (1, 100, 220, 500));
    }
}

impl Settings {
    /// Le visualiseur audio est-il demandé quelque part (overlay ou barre des tâches) ?
    pub fn visualizer_wanted(&self) -> bool {
        (self.overlay_enabled && self.overlay.show_visualizer) || (self.taskbar_enabled && self.taskbar.show_visualizer)
    }

    /// Type d'activité Discord de la plateforme (valeurs valides : 0, 2, 3).
    pub fn activity_type_for(&self, p: Platform) -> u8 {
        let t = self.discord_activity_types.get(p.id()).copied().unwrap_or(self.discord_activity_type);
        if matches!(t, 0 | 2 | 3) { t } else { 2 }
    }

    /// Identifiant d'application Discord à utiliser selon la plateforme choisie.
    pub fn discord_id_for(&self, p: Platform) -> &str {
        let own = self.discord_override(p);
        if own.is_empty() { p.default_discord_id() } else { own }
    }

    /// Identifiant Discord enregistré pour une plateforme (Deezer : l'identifiant principal).
    pub fn discord_override(&self, p: Platform) -> &str {
        match p {
            Platform::Deezer => &self.discord_client_id,
            Platform::Spotify => &self.discord_client_id_spotify,
            Platform::Youtube => &self.discord_client_id_youtube,
            Platform::Twitch => &self.discord_client_id_twitch,
            Platform::Local => &self.discord_client_id_local,
        }
    }

    /// La plateforme est-elle activée ?
    pub fn platform_allowed(&self, p: Platform) -> bool {
        match p {
            Platform::Deezer => self.deezer_enabled,
            Platform::Spotify => self.spotify_enabled,
            Platform::Youtube => self.youtube_enabled,
            Platform::Twitch => self.twitch_enabled,
            Platform::Local => self.local_enabled,
        }
    }

    /// Plateformes activées, dans l'ordre d'affichage (jamais vide : Deezer à défaut).
    pub fn active_platforms(&self) -> Vec<Platform> {
        let v: Vec<Platform> = Platform::ALL.into_iter().filter(|p| self.platform_allowed(*p)).collect();
        if v.is_empty() { vec![Platform::Deezer] } else { v }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            platform: Platform::default(),
            deezer_enabled: true,
            spotify_enabled: true,
            discord_enabled: true,
            minecraft_enabled: true,
            autostart_services: true,
            launch_with_windows: false,
            check_updates: true,
            notify_updates: true,
            extension_dir: None,
            discord_client_id: DEFAULT_DISCORD_CLIENT_ID.into(),
            discord_client_id_spotify: DEFAULT_DISCORD_CLIENT_ID_SPOTIFY.into(),
            discord_client_id_youtube: DEFAULT_DISCORD_CLIENT_ID_YOUTUBE.into(),
            discord_client_id_twitch: DEFAULT_DISCORD_CLIENT_ID_TWITCH.into(),
            discord_client_id_local: DEFAULT_DISCORD_CLIENT_ID_LOCAL.into(),
            discord_activity_type: 2,
            discord_activity_types: Default::default(),
            discord_show_paused: true,
            discord_lines: Default::default(),
            hotkeys: Default::default(),
            hotkey_volume_step: 5,
            overlay_enabled: false,
            overlay: OverlayConfig::default(),
            theme_color: ColorPreset::Blue,
            design: DESIGN,
            theme_hue: 0.75,
            last_seen_version: String::new(),
            theme_blur: false,
            history_enabled: true,
            language: None,
            theme_mode: ColorMode::Solid,
            theme_color2: ColorPreset::Pink,
            theme_hue2: 0.9,
            theme_gradient_dir: GradientDir::Vertical,
            run_in_background: true,
            taskbar_enabled: false,
            phonebox_enabled: false,
            taskbar: TaskbarConfig::default(),
            youtube_enabled: false,
            twitch_enabled: false,
            local_enabled: false,
            stream_enabled: false,
            stream_port: crate::stream::DEFAULT_PORT,
            stream_style: StreamStyle::default(),
            spotify_official: false,
            spotify_client_id: String::new(),
            setup_step: 0,
            browser: String::new(),
        }
    }
}

/// Écriture ATOMIQUE : le contenu complet est écrit dans un fichier voisin puis renommé par-dessus l'ancien. Une coupure ou un
/// plantage en cours d'écriture laisse donc l'ancienne version intacte (avant : fichier tronqué, réglages ou jeton perdus).
pub(crate) fn write_private(path: &Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner()); // un seul écrivain à la fois (même fichier temporaire)
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension("json.tmp");
    let result = (|| {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600); // jamais lisible par les autres, même un instant
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Charge (ou crée au premier lancement) `bridge.json`.
pub fn load_bridge(dir: &Path) -> std::io::Result<BridgeConfig> {
    let file = dir.join("bridge.json");
    let mut cfg: BridgeConfig = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(BridgeConfig { port: 0, token: String::new() });
    let mut dirty = false;
    if cfg.port < 1024 {
        cfg.port = DEFAULT_BRIDGE_PORT;
        dirty = true;
    }
    if cfg.token.len() < 24 {
        cfg.token = random_token(24);
        dirty = true;
    }
    if dirty {
        write_private(&file, &serde_json::to_string_pretty(&cfg).unwrap())?;
    }
    Ok(cfg)
}

pub fn save_settings(dir: &Path, s: &Settings) -> std::io::Result<()> {
    write_private(&dir.join("compagnon.json"), &serde_json::to_string_pretty(s).unwrap())
}

pub fn save_bridge(dir: &Path, b: &BridgeConfig) -> std::io::Result<()> {
    write_private(&dir.join("bridge.json"), &serde_json::to_string_pretty(b).unwrap())
}

/// Charge (ou crée) `compagnon.json`. Les anciennes clés inconnues (ex. réglages téléphone d'une version
/// précédente) sont ignorées puis supprimées à la réécriture du fichier.
pub fn load_settings(dir: &Path) -> std::io::Result<Settings> {
    let file = dir.join("compagnon.json");
    let raw = std::fs::read_to_string(&file).ok();
    let parsed = raw.as_deref().map(serde_json::from_str::<Settings>);
    if matches!(parsed, Some(Err(_))) {
        // fichier illisible : on en garde une copie avant qu'il ne soit réécrit avec les valeurs par défaut
        let _ = std::fs::copy(&file, dir.join("compagnon.json.illisible"));
    }
    let mut s: Settings = parsed.and_then(Result::ok).unwrap_or_default().sanitized();
    // Installation déjà utilisée avant l'assistant de première installation : on ne le lui impose pas.
    let legacy = raw.as_deref().is_some_and(|t| !t.contains("setup_step"));
    if legacy {
        s.setup_step = SETUP_DONE;
    }
    // Fichier d'avant le choix de PLUSIEURS plateformes : une seule était sélectionnée. Deezer et Spotify (toujours disponibles
    // avant) restent actifs ; YouTube / Twitch ne le sont que s'ils étaient la plateforme choisie (jamais de source « volée »).
    let single_platform = raw.as_deref().is_some_and(|t| !t.contains("deezer_enabled"));
    if single_platform {
        s.deezer_enabled = true;
        s.spotify_enabled = true;
        s.youtube_enabled = s.platform == Platform::Youtube;
        s.twitch_enabled = s.platform == Platform::Twitch;
        s = s.sanitized();
    }
    // Fichier d'avant le choix du navigateur et la distinction « Spotify web » / « Spotify appli ».
    let before_choices = raw.as_deref().is_some_and(|t| !t.contains("\"browser\""));
    if before_choices {
        // assistant terminé (ancienne valeur 4) : il le reste ; en cours de route : il reprend au premier écran
        s.setup_step = if legacy || s.setup_step >= 4 { SETUP_DONE } else { 0 };
        // le raccourci « Spotify » de quelqu'un qui écoutait par son compte désigne maintenant « Spotify appli »
        if s.spotify_official && let Some(combo) = s.hotkeys.remove("platform_spotify") {
            s.hotkeys.insert("platform_spotify_app".into(), combo);
        }
    }
    let stale = raw.as_deref().is_some_and(|t| t.contains("phone") || t.contains("mobile_"));
    if raw.is_none() || stale || legacy || single_platform || before_choices {
        save_settings(dir, &s)?;
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    #[test]
    fn removed_dots_style_opens_as_bars_and_overlay_defaults_are_kept() {
        let s: super::VizStyle = serde_json::from_str("\"dots\"").unwrap();
        assert_eq!(s, super::VizStyle::Bars);
        let c: super::OverlayConfig = serde_json::from_str("{}").unwrap();
        assert!(!c.visualizer_on_lyrics, "par défaut : au-dessus des paroles");
    }

    #[test]
    fn legacy_settings_skip_the_setup_wizard_but_new_ones_get_it() {
        let dir = std::env::temp_dir().join(format!("mc-cfg-wiz-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // première installation : pas de fichier → assistant à l'étape 0
        assert_eq!(load_settings(&dir).unwrap().setup_step, 0);
        // installation existante (fichier sans la clé) → pas d'assistant
        std::fs::write(dir.join("compagnon.json"), r#"{"discord_enabled":false}"#).unwrap();
        let s = load_settings(&dir).unwrap();
        assert_eq!(s.setup_step, SETUP_DONE);
        assert!(!s.discord_enabled && s.deezer_enabled && s.spotify_enabled && !s.youtube_enabled && !s.twitch_enabled);
        assert_eq!(load_settings(&dir).unwrap().setup_step, SETUP_DONE, "persisté");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn activity_type_per_platform_with_fallback() {
        let mut s = Settings::default();
        assert_eq!(s.activity_type_for(Platform::Youtube), 2);
        s.discord_activity_type = 0;
        assert_eq!(s.activity_type_for(Platform::Deezer), 0, "retombe sur le réglage global");
        s.discord_activity_types.insert("youtube".into(), 3);
        assert_eq!((s.activity_type_for(Platform::Youtube), s.activity_type_for(Platform::Twitch)), (3, 0));
        s.discord_activity_types.insert("twitch".into(), 9);
        assert_eq!(s.activity_type_for(Platform::Twitch), 2, "valeur invalide ignorée");
        let old: Settings = serde_json::from_str(r#"{"discord_activity_type":0}"#).unwrap();
        assert!(old.discord_show_paused && old.activity_type_for(Platform::Spotify) == 0, "ancien fichier de réglages");
    }

    #[test]
    fn discord_id_follows_platform_with_fallback() {
        let mut s = Settings::default();
        assert_eq!(s.discord_id_for(Platform::Deezer), DEFAULT_DISCORD_CLIENT_ID);
        assert_eq!(s.discord_id_for(Platform::Spotify), "1572584915520716850", "identifiants par défaut");
        assert_eq!(s.discord_id_for(Platform::Youtube), "1572724079423787198");
        assert_eq!(s.discord_id_for(Platform::Twitch), "1572724280112980119");
        s.discord_client_id_spotify = "42".into();
        assert_eq!(s.discord_id_for(Platform::Spotify), "42");
        s.discord_client_id_spotify.clear();
        assert_eq!(s.discord_id_for(Platform::Spotify), DEFAULT_DISCORD_CLIENT_ID_SPOTIFY, "vide = identifiant par défaut de la plateforme");
        s.discord_client_id_twitch = "7".into();
        assert_eq!(s.discord_id_for(Platform::Twitch), "7");
        assert_eq!(s.discord_id_for(Platform::Youtube), DEFAULT_DISCORD_CLIENT_ID_YOUTUBE, "chaque plateforme a le sien");
        s.youtube_enabled = false;
        assert!(!s.platform_allowed(Platform::Youtube) && s.platform_allowed(Platform::Deezer) && s.platform_allowed(Platform::Spotify));
        assert_eq!(Platform::of_state(&serde_json::json!({"provider":"youtube"})), Platform::Youtube);
        assert_eq!(Platform::of_state(&serde_json::json!({"provider":"twitch"})), Platform::Twitch);
        assert_eq!(Platform::of_state(&serde_json::json!({"provider":"?"})), Platform::Deezer);
        let old: Settings = serde_json::from_str(r#"{"discord_enabled":true}"#).unwrap();
        assert_eq!(old.discord_client_id_spotify, DEFAULT_DISCORD_CLIENT_ID_SPOTIFY, "ancien fichier de réglages : identifiants par défaut");
    }

    use super::*;

    #[test]
    fn bridge_config_is_created_then_stable() {
        let dir = std::env::temp_dir().join(format!("dc-test-{}", random_token(6)));
        let a = load_bridge(&dir).unwrap();
        assert_eq!(a.port, DEFAULT_BRIDGE_PORT);
        assert!(a.token.len() >= 24);
        let b = load_bridge(&dir).unwrap();
        assert_eq!(a.token, b.token, "le jeton doit survivre au redémarrage");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_node_bridge_format() {
        let dir = std::env::temp_dir().join(format!("dc-test-{}", random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bridge.json"), r#"{"port": 47653, "token": "aaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#).unwrap();
        let c = load_bridge(&dir).unwrap();
        assert_eq!(c.token, "aaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn settings_roundtrip_and_old_phone_keys_are_dropped() {
        let dir = std::env::temp_dir().join(format!("dc-test-{}", random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("compagnon.json"),
            r#"{"discord_enabled": false, "phone_enabled": true, "phone_token": "x", "mobile_enabled": true, "mobile_token": "y", "mobile_port": 3000}"#,
        )
        .unwrap();
        let s = load_settings(&dir).unwrap();
        assert!(!s.discord_enabled, "l'ancien interrupteur Discord est conservé");
        assert!(s.minecraft_enabled, "les nouveaux ont leur défaut");
        let raw = std::fs::read_to_string(dir.join("compagnon.json")).unwrap();
        assert!(!raw.contains("phone_") && !raw.contains("mobile"), "plus aucune trace de l'ancien téléphone : {raw}");
        let mut s2 = s.clone();
        s2.discord_enabled = false;
        s2.launch_with_windows = true;
        save_settings(&dir, &s2).unwrap();
        assert_eq!(load_settings(&dir).unwrap(), s2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_new_look_turns_the_untouched_violet_blue_only_once() {
        let migrate = |json: &str| serde_json::from_str::<Settings>(json).unwrap().sanitized().theme_color;
        assert_eq!(migrate(r#"{"theme_color":"violet"}"#), ColorPreset::Blue);
        assert_eq!(migrate(r#"{"theme_color":"pink"}"#), ColorPreset::Pink, "une couleur choisie est gardée");
        assert_eq!(migrate(r#"{"theme_color":"violet","design":2}"#), ColorPreset::Violet, "violet rechoisi ensuite : gardé");
    }

    #[test]
    fn new_features_default_off_and_old_files_still_load() {
        let dir = std::env::temp_dir().join(format!("dc-test-{}", random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        // fichier d'avant l'overlay / la barre des tâches
        std::fs::write(dir.join("compagnon.json"), r#"{"discord_enabled": false, "sync_enabled": false}"#).unwrap();
        let s = load_settings(&dir).unwrap();
        assert!(!s.overlay_enabled && !s.taskbar_enabled, "nouveautés désactivées par défaut");
        assert!(!s.discord_enabled, "anciens réglages conservés (les clés inconnues sont ignorées)");
        assert_eq!(s.overlay, OverlayConfig::default(), "réglages d'overlay par défaut = ceux du mod Minecraft");
        assert_eq!((s.theme_color, s.theme_hue), (ColorPreset::Blue, 0.75), "nouvelle apparence : bleu par défaut");
        assert!(s.run_in_background);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn overlay_settings_roundtrip_and_are_sanitized() {
        let dir = std::env::temp_dir().join(format!("dc-test-{}", random_token(6)));
        let mut s = Settings { overlay_enabled: true, taskbar_enabled: true, theme_color: ColorPreset::Custom, theme_hue: 0.33, ..Settings::default() };
        s.overlay.style = OverlayStyle::Modern;
        s.overlay.position = OverlayPosition::Custom;
        s.overlay.pos_x = 0.25;
        s.overlay.scale = 1.5;
        s.overlay.clickable = true;
        save_settings(&dir, &s).unwrap();
        assert_eq!(load_settings(&dir).unwrap(), s);
        let raw = std::fs::read_to_string(dir.join("compagnon.json")).unwrap();
        assert!(raw.contains("\"modern\"") && raw.contains("\"custom\""), "noms lisibles dans le fichier : {raw}");
        // fichier édité à la main : tout est ramené dans les plages, valeurs aberrantes comprises
        std::fs::write(
            dir.join("compagnon.json"),
            r#"{"theme_hue": 7, "overlay": {"scale": 50, "opacity": 0, "pos_x": -3, "pos_y": 9, "custom_hue": 2}}"#,
        )
        .unwrap();
        let t = load_settings(&dir).unwrap();
        assert_eq!((t.overlay.scale, t.overlay.opacity, t.overlay.pos_x, t.overlay.pos_y, t.overlay.custom_hue), (2.0, 0.2, 0.0, 1.0, 1.0));
        assert_eq!(t.theme_hue, 1.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn color_presets_match_the_minecraft_mod() {
        assert_eq!(ColorPreset::Violet.accent(0.0), [0xA2, 0x38, 0xFF]);
        assert_eq!(ColorPreset::Green.accent(0.0), [0x22, 0xC5, 0x5E]);
        assert_eq!(ColorPreset::White.accent(0.0), [0xE5, 0xE7, 0xEB]);
        // Color.HSBtoRGB(0.75, 0.78, 1.0) en Java = 0x9C38FF ; teinte 0 = rouge pur désaturé
        assert_eq!(ColorPreset::Custom.accent(0.75), [0x9C, 0x38, 0xFF]);
        assert_eq!(ColorPreset::Custom.accent(0.0), [0xFF, 0x38, 0x38]);
        assert_eq!(ColorPreset::Custom.accent(1.0), [0xFF, 0x38, 0x38], "la teinte 1 boucle sur la teinte 0");
        assert_eq!(ColorPreset::ALL.len(), 10);
    }

    #[test]
    fn safe_eq_works() {
        assert!(safe_eq("abc", "abc"));
        assert!(!safe_eq("abc", "abd"));
        assert!(!safe_eq("abc", "abcd"));
    }

    #[test]
    fn overlay_drag_and_font_defaults_and_old_files() {
        let d = OverlayConfig::default();
        assert!(d.drag_anywhere, "déplacement libre par défaut");
        assert_eq!(d.font, "", "police par défaut");
        let old: OverlayConfig = serde_json::from_str(r#"{"style":"classic","opacity":0.5}"#).unwrap();
        assert!(old.drag_anywhere && old.font.is_empty(), "un ancien fichier de réglages reste lisible");
        let long = OverlayConfig { font: format!("  {}  ", "x".repeat(500)), ..OverlayConfig::default() }.sanitized();
        assert_eq!(long.font.len(), 120);
    }

    #[test]
    fn writes_are_atomic_and_leave_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("mc-cfg-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        save_settings(&dir, &Settings::default()).unwrap();
        let s = Settings { discord_enabled: false, ..Settings::default() };
        save_settings(&dir, &s).unwrap();
        assert!(!load_settings(&dir).unwrap().discord_enabled);
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert_eq!(names, vec!["compagnon.json".to_string()], "aucun fichier temporaire ne reste : {names:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("compagnon.json")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_from_before_the_browser_and_spotify_app_choices_are_migrated() {
        let dir = std::env::temp_dir().join(format!("mc-cfg-choices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = |step: u8| format!(r#"{{"setup_step":{step},"deezer_enabled":true,"spotify_enabled":true,"spotify_official":true,"hotkeys":{{"platform_spotify":"Ctrl+Alt+S"}}}}"#);
        std::fs::write(dir.join("compagnon.json"), old(4)).unwrap();
        let s = load_settings(&dir).unwrap();
        assert_eq!(s.setup_step, SETUP_DONE, "assistant déjà terminé : il ne revient pas");
        assert!(Choice::SpotifyApp.is_on(&s) && !Choice::SpotifyWeb.is_on(&s));
        assert_eq!(s.hotkeys.get("platform_spotify_app").map(String::as_str), Some("Ctrl+Alt+S"));
        assert!(!s.hotkeys.contains_key("platform_spotify"));
        assert_eq!(load_settings(&dir).unwrap().setup_step, SETUP_DONE, "persisté");
        // assistant interrompu avec une ancienne version : il reprend aux choix
        std::fs::write(dir.join("compagnon.json"), old(2)).unwrap();
        assert_eq!(load_settings(&dir).unwrap().setup_step, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_settings_file_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("mc-cfg-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("compagnon.json"), "{ ceci n'est pas du json").unwrap();
        let s = load_settings(&dir).unwrap();
        assert_eq!(s.setup_step, SETUP_DONE, "installation existante : l'assistant n'est pas relancé");
        assert_eq!(std::fs::read_to_string(dir.join("compagnon.json.illisible")).unwrap(), "{ ceci n'est pas du json");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
