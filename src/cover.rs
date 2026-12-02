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

pub async fn fetch(url: &str) -> Result<Cover, String> {
    if !allowed(url) {
        return Err("domaine de pochette non autorisé".into());
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).build().map_err(|e| e.to_string())?;
    let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > 5 * 1024 * 1024 {
        return Err("pochette trop volumineuse".into());
    }
    decode(&bytes)
}

/// Décode et réduit l'image (320 px max).
pub fn decode(bytes: &[u8]) -> Result<Cover, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?.thumbnail(320, 320).to_rgba8();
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
