//! Téléchargement de la pochette pour l'interface (mêmes domaines autorisés que le cache de pochettes du mod).

use std::time::Duration;

pub struct Cover {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Couleur d'accent d'une pochette : la teinte dominante parmi les couleurs vives (les pixels gris, noirs ou presque blancs
/// comptent peu), éclaircie et saturée juste assez pour rester lisible sur le fond sombre de l'overlay.
/// Pochette sans couleur (noir et blanc) : gris clair.
pub fn accent(rgba: &[u8], width: usize, height: usize) -> [u8; 3] {
    const BINS: usize = 24;
    let mut weight = [0f32; BINS];
    let mut sum = [[0f32; 3]; BINS];
    let step = ((width * height) / 4096).max(1); // ~4000 pixels suffisent
    let mut i = 0;
    while i < width * height && (i + 1) * 4 <= rgba.len() {
        let p = &rgba[i * 4..i * 4 + 4];
        i += step;
        if p[3] < 128 {
            continue;
        }
        let (h, s, v) = rgb_to_hsv(p[0], p[1], p[2]);
        let w = s * s * (1.0 - (v - 0.7).abs().min(0.7)) + 0.0005; // vif et ni trop sombre ni délavé
        let b = ((h * BINS as f32) as usize).min(BINS - 1);
        weight[b] += w;
        for c in 0..3 {
            sum[b][c] += w * p[c] as f32;
        }
    }
    // Un pic de teinte regroupe ses voisines : on évite de couper une couleur à cheval sur deux cases.
    let score = |b: usize| weight[b] + 0.5 * (weight[(b + 1) % BINS] + weight[(b + BINS - 1) % BINS]);
    let best = (0..BINS).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap_or(0);
    if weight[best] <= 0.0 {
        return [0xE5, 0xE7, 0xEB];
    }
    let avg = [sum[best][0] / weight[best], sum[best][1] / weight[best], sum[best][2] / weight[best]];
    let (h, s, v) = rgb_to_hsv(avg[0] as u8, avg[1] as u8, avg[2] as u8);
    if s < 0.12 {
        return [0xE5, 0xE7, 0xEB]; // pochette quasi grise
    }
    crate::config::hsb_to_rgb(h, s.clamp(0.45, 0.9), v.max(0.78))
}

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h.rem_euclid(1.0), if max == 0.0 { 0.0 } else { d / max }, max)
}

/// https uniquement, et seulement les domaines des pochettes Deezer et Spotify.
pub fn allowed(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    if u.scheme() != "https" {
        return false;
    }
    let Some(h) = u.host_str() else { return false };
    ["dzcdn.net", "deezer.com", "scdn.co", "spotifycdn.com", "ytimg.com", "ggpht.com", "googleusercontent.com", "jtvnw.net", "mzstatic.com"].iter().any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

/// Lien affichable dans Discord (titre cliquable) : https uniquement, et seulement les sites des plateformes prises en charge
/// (une page compromise ne peut pas y glisser un lien d'hameçonnage).
pub fn link_allowed(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    if u.scheme() != "https" || url.len() > 512 {
        return false;
    }
    let Some(h) = u.host_str() else { return false };
    ["deezer.com", "spotify.com", "youtube.com", "youtu.be", "twitch.tv"].iter().any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

pub async fn fetch(url: &str) -> Result<Cover, String> {
    if let Some(bytes) = local_get(url) {
        return decode(&bytes);
    }
    if !allowed(url) {
        return Err("domaine de pochette non autorisé".into());
    }
    // Une redirection n'est suivie que vers un domaine de pochettes autorisé.
    let policy = reqwest::redirect::Policy::custom(|att| {
        if att.previous().len() < 4 && allowed(att.url().as_str()) { att.follow() } else { att.stop() }
    });
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).redirect(policy).build().map_err(|e| e.to_string())?;
    let mut resp = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    // Lecture par morceaux : on s'arrête dès que la limite est dépassée, sans télécharger le reste.
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > MAX_COVER_BYTES {
            return Err("pochette trop volumineuse".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    decode(&bytes)
}

const MAX_COVER_BYTES: usize = 5 * 1024 * 1024;

/// Pochettes des fichiers locaux : elles restent en mémoire de l'application (jamais envoyées ailleurs) et sont désignées par une
/// adresse interne `mc-local://N`. Cette adresse n'est volontairement pas `allowed` : Discord, OBS, le mod et le Stream Deck la refusent.
const LOCAL_SCHEME: &str = "mc-local://";
const LOCAL_MAX: usize = 16;

fn local_store() -> &'static std::sync::Mutex<(u64, Vec<(u64, std::sync::Arc<Vec<u8>>)>)> {
    static S: std::sync::OnceLock<std::sync::Mutex<(u64, Vec<(u64, std::sync::Arc<Vec<u8>>)>)>> = std::sync::OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new((0, Vec::new())))
}

/// Garde l'image (au plus 16 en mémoire, la plus ancienne part la première) et renvoie son adresse interne.
pub fn register_local(bytes: Vec<u8>) -> String {
    let mut g = local_store().lock().unwrap_or_else(|e| e.into_inner());
    g.0 += 1;
    let id = g.0;
    g.1.push((id, std::sync::Arc::new(bytes)));
    if g.1.len() > LOCAL_MAX {
        g.1.remove(0);
    }
    format!("{LOCAL_SCHEME}{id}")
}

/// Les octets d'une image gardée par `register_local`.
pub fn local_bytes(url: &str) -> Option<std::sync::Arc<Vec<u8>>> {
    let id: u64 = url.strip_prefix(LOCAL_SCHEME)?.parse().ok()?;
    local_store().lock().unwrap_or_else(|e| e.into_inner()).1.iter().find(|(i, _)| *i == id).map(|(_, b)| b.clone())
}

/// Vignettes reçues de l'hôte par un ami (en mémoire seulement, même règle que `mc-local`).
const FRIEND_SCHEME: &str = "mc-friend://";
const FRIEND_MAX: usize = 500;
static FRIEND: std::sync::Mutex<Vec<(String, std::sync::Arc<Vec<u8>>)>> = std::sync::Mutex::new(Vec::new());

pub fn register_friend(id: &str, bytes: Vec<u8>) {
    let mut g = FRIEND.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|(i, _)| i != id);
    g.push((id.to_string(), std::sync::Arc::new(bytes)));
    if g.len() > FRIEND_MAX {
        g.remove(0);
    }
}

/// Adresse interne d'une vignette déjà reçue.
pub fn friend_url(id: &str) -> Option<String> {
    FRIEND.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(i, _)| i == id).then(|| format!("{FRIEND_SCHEME}{id}"))
}

pub fn is_local(url: &str) -> bool {
    url.starts_with(LOCAL_SCHEME) || url.starts_with(CACHE_SCHEME) || url.starts_with(FRIEND_SCHEME)
}

/// Pochettes préparées sur le disque (`crate::coverstore`) : `mc-cache://empreinte`, refusée partout ailleurs comme `mc-local`.
const CACHE_SCHEME: &str = "mc-cache://";
static CACHE_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

pub fn set_cache_dir(dir: &std::path::Path) {
    *CACHE_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_path_buf());
}

pub fn cache_url(key: &str) -> String {
    format!("{CACHE_SCHEME}{key}")
}

/// Lit une image du cache. `key` doit être une empreinte : jamais un chemin.
pub fn cache_read(key: &str) -> Option<Vec<u8>> {
    if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let dir = CACHE_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    std::fs::read(dir.join(format!("{key}.jpg"))).ok()
}

fn local_get(url: &str) -> Option<std::sync::Arc<Vec<u8>>> {
    if let Some(key) = url.strip_prefix(CACHE_SCHEME) {
        return cache_read(key).map(std::sync::Arc::new);
    }
    if let Some(id) = url.strip_prefix(FRIEND_SCHEME) {
        return FRIEND.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(i, _)| i == id).map(|(_, b)| b.clone());
    }
    let id: u64 = url.strip_prefix(LOCAL_SCHEME)?.parse().ok()?;
    local_store().lock().unwrap_or_else(|e| e.into_inner()).1.iter().find(|(i, _)| *i == id).map(|(_, b)| b.clone())
}

/// Décode et réduit l'image (320 px max). Dimensions et mémoire bornées : une image piégée (petit fichier, énorme une fois
/// décompressé) est refusée au lieu de saturer la mémoire.
pub fn decode(bytes: &[u8]) -> Result<Cover, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| e.to_string())?.thumbnail(320, 320).to_rgba8();
    Ok(Cover { width: img.width() as usize, height: img.height() as usize, rgba: img.into_raw() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_downsizes_jpeg_and_png() {
        let img = image::RgbImage::from_pixel(800, 400, image::Rgb([200, 30, 90]));
        for fmt in [image::ImageFormat::Jpeg, image::ImageFormat::Png] {
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, fmt).unwrap();
            let c = decode(buf.get_ref()).unwrap();
            assert_eq!((c.width, c.height), (320, 160));
            assert_eq!(c.rgba.len(), 320 * 160 * 4);
        }
        assert!(decode(b"pas une image").is_err());
    }

    #[test]
    fn oversized_dimensions_are_refused() {
        let img = image::RgbImage::from_pixel(9000, 2, image::Rgb([1, 2, 3]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        assert!(decode(buf.get_ref()).is_err());
    }

    #[test]
    fn links_only_to_supported_sites() {
        assert!(link_allowed("https://www.deezer.com/track/1"));
        assert!(link_allowed("https://open.spotify.com/track/abc"));
        assert!(link_allowed("https://music.youtube.com/watch?v=x"));
        assert!(link_allowed("https://www.twitch.tv/someone"));
        assert!(!link_allowed("http://www.deezer.com/track/1"));
        assert!(!link_allowed("https://deezer.com.evil.example/x"));
        assert!(!link_allowed("https://evil.example/https://deezer.com"));
        assert!(!link_allowed("javascript:alert(1)"));
    }

    fn flat(rgb: [u8; 3], n: usize) -> Vec<u8> {
        (0..n).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect()
    }

    #[test]
    fn accent_follows_the_dominant_vivid_colour() {
        // pochette rouge : l'accent est rouge
        let a = accent(&flat([200, 20, 30], 100 * 100), 100, 100);
        assert!(a[0] > 180 && a[1] < 120 && a[2] < 120, "{a:?}");
        // bleu
        let a = accent(&flat([20, 60, 220], 100 * 100), 100, 100);
        assert!(a[2] > 180 && a[0] < 120, "{a:?}");
        // beaucoup de noir avec un peu de vert vif : le vert gagne
        let mut px = flat([5, 5, 5], 80 * 100);
        px.extend(flat([30, 220, 60], 20 * 100));
        let a = accent(&px, 100, 100);
        assert!(a[1] > a[0] && a[1] > a[2], "{a:?}");
    }

    #[test]
    fn accent_of_grey_or_empty_cover_is_light_grey() {
        assert_eq!(accent(&flat([128, 128, 128], 400), 20, 20), [0xE5, 0xE7, 0xEB]);
        assert_eq!(accent(&flat([0, 0, 0], 400), 20, 20), [0xE5, 0xE7, 0xEB]);
        assert_eq!(accent(&[], 0, 0), [0xE5, 0xE7, 0xEB]);
    }

    #[test]
    fn accent_is_always_readable() {
        // brun foncé : éclairci
        let a = accent(&flat([60, 30, 10], 400), 20, 20);
        assert!(a.iter().copied().max().unwrap() >= 190, "{a:?}");
    }

    #[test]
    fn only_deezer_https_hosts() {
        assert!(allowed("https://cdn-images.dzcdn.net/images/cover/x/500x500.jpg"));
        assert!(allowed("https://e-cdns-images.dzcdn.net/a.jpg"));
        assert!(!allowed("http://cdn-images.dzcdn.net/a.jpg"));
        assert!(!allowed("https://evil.example/a.jpg"));
        assert!(!allowed("https://dzcdn.net.evil.example/a.jpg"));
        assert!(!allowed("https://notdzcdn.net/a.jpg"));
    }

    #[test]
    fn spotify_cover_hosts_are_allowed_over_https_only() {
        assert!(allowed("https://i.scdn.co/image/ab67616d00001e02abc"));
        assert!(allowed("https://image-cdn-ak.spotifycdn.com/image/abc"));
        assert!(!allowed("http://i.scdn.co/image/abc"));
        assert!(!allowed("https://scdn.co.evil.example/a.jpg"));
        assert!(allowed("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"));
        assert!(allowed("https://static-cdn.jtvnw.net/previews-ttv/live_user_ninja-440x248.jpg"));
        assert!(allowed("https://yt3.ggpht.com/abc"));
        assert!(!allowed("http://i.ytimg.com/a.jpg"));
        assert!(!allowed("https://ytimg.com.evil.example/a.jpg"));
        assert!(!allowed("https://notjtvnw.net/a.jpg"));
        assert!(!allowed("https://notscdn.co/a.jpg"));
    }
}
