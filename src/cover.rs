//! Téléchargement de la pochette pour l'interface (mêmes domaines autorisés que le cache de pochettes du mod).

use std::time::Duration;

pub struct Cover {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// https uniquement, et seulement les domaines des pochettes Deezer et Spotify.
pub fn allowed(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    if u.scheme() != "https" {
        return false;
    }
    let Some(h) = u.host_str() else { return false };
    ["dzcdn.net", "deezer.com", "scdn.co", "spotifycdn.com", "ytimg.com", "ggpht.com", "googleusercontent.com", "jtvnw.net"].iter().any(|d| h == *d || h.ends_with(&format!(".{d}")))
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
