//! Pochette courante, partagée entre le tableau de bord et l'overlay : UN téléchargement par morceau, quel que soit
//! le nombre de fenêtres qui l'affichent (les textures egui sont communes à toutes les fenêtres).

use crate::LockExt as _;
use crate::cover::{self, Cover};
use eframe::egui;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub type Fetcher = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<Cover, String>> + Send>> + Send + Sync>;

#[derive(Default)]
struct Inner {
    url: Option<String>,
    tex: Option<egui::TextureHandle>,
    accent: Option<[u8; 3]>,
    /// Version minuscule de la pochette : étirée sur la fenêtre, elle donne un fond flou.
    blur: Option<egui::TextureHandle>,
    pending: Option<(String, Result<Cover, String>)>,
}

#[derive(Clone)]
pub struct Covers {
    inner: Arc<Mutex<Inner>>,
    rt: tokio::runtime::Handle,
    fetcher: Fetcher,
}

impl Covers {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self::with_fetcher(rt, Arc::new(|u| Box::pin(async move { cover::fetch(&u).await })))
    }

    /// Couleur d'accent de la pochette courante (None tant qu'elle n'est pas arrivée).
    pub fn accent(&self) -> Option<[u8; 3]> {
        self.inner.relock().accent
    }

    /// Pochette floutée (fond de la fenêtre), None tant qu'elle n'est pas arrivée.
    pub fn blur_texture(&self) -> Option<egui::TextureHandle> {
        self.inner.relock().blur.clone()
    }

    /// Cache de pochettes multiples partageant le même environnement d'exécution.
    pub fn set(&self) -> CoverSet {
        CoverSet::new(self.rt.clone())
    }

    pub fn with_fetcher(rt: tokio::runtime::Handle, fetcher: Fetcher) -> Self {
        Self { inner: Arc::default(), rt, fetcher }
    }

    /// Texture de la pochette de `url` (None tant qu'elle n'est pas arrivée). Lance le téléchargement au changement d'adresse.
    pub fn texture(&self, ctx: &egui::Context, url: Option<&str>) -> Option<egui::TextureHandle> {
        let mut g = self.inner.relock();
        if g.url.as_deref() != url {
            g.url = url.map(str::to_string);
            g.tex = None;
            g.accent = None;
            g.blur = None;
            g.pending = None;
            if let Some(u) = url {
                let (inner, ctx, fetch, u) = (self.inner.clone(), ctx.clone(), self.fetcher.clone(), u.to_string());
                self.rt.spawn(async move {
                    let r = fetch(u.clone()).await;
                    inner.relock().pending = Some((u, r));
                    ctx.request_repaint(); // réveille toutes les fenêtres
                });
            }
        }
        if let Some((u, r)) = g.pending.take()
            && g.url.as_deref() == Some(u.as_str()) {
                match r {
                    Ok(c) => {
                        g.accent = Some(cover::accent(&c.rgba, c.width, c.height));
                        let img = egui::ColorImage::from_rgba_unmultiplied([c.width, c.height], &c.rgba);
                        g.tex = Some(ctx.load_texture("cover", img, egui::TextureOptions::LINEAR));
                        let (bw, bh, small) = shrink(&c.rgba, c.width, c.height, 24);
                        g.blur = Some(ctx.load_texture("cover-blur", egui::ColorImage::from_rgba_unmultiplied([bw, bh], &small), egui::TextureOptions::LINEAR));
                    }
                    Err(e) => tracing::debug!("pochette indisponible : {e}"),
                }
            }
        g.tex.clone()
    }
}

/// Réduit une image RGBA à `n` × `n` pixels par moyenne de zones (le flou vient ensuite de l'agrandissement lissé).
pub fn shrink(rgba: &[u8], w: usize, h: usize, n: usize) -> (usize, usize, Vec<u8>) {
    let mut out = vec![0u8; n * n * 4];
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return (n, n, out);
    }
    for oy in 0..n {
        for ox in 0..n {
            let (x0, x1) = (ox * w / n, ((ox + 1) * w / n).max(ox * w / n + 1).min(w));
            let (y0, y1) = (oy * h / n, ((oy + 1) * h / n).max(oy * h / n + 1).min(h));
            let mut acc = [0u64; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    for (k, a) in acc.iter_mut().enumerate() {
                        *a += rgba[(y * w + x) * 4 + k] as u64;
                    }
                }
            }
            let cnt = ((x1 - x0) * (y1 - y0)) as u64;
            for (k, a) in acc.iter().enumerate() {
                out[(oy * n + ox) * 4 + k] = (a / cnt) as u8;
            }
        }
    }
    (n, n, out)
}

/// Plusieurs pochettes à la fois (fenêtre des playlists : une par ligne). Un téléchargement par adresse, 6 en parallèle au plus.
#[derive(Clone)]
pub struct CoverSet {
    inner: Arc<Mutex<SetInner>>,
    rt: tokio::runtime::Handle,
    gate: Arc<tokio::sync::Semaphore>,
}

#[derive(Default)]
struct SetInner {
    map: std::collections::HashMap<String, Slot>,
    ready: Vec<(String, Result<Cover, String>)>,
}

enum Slot {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

impl CoverSet {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self { inner: Arc::default(), rt, gate: Arc::new(tokio::sync::Semaphore::new(6)) }
    }

    /// Texture de la pochette (None tant qu'elle n'est pas arrivée, ou si elle est indisponible).
    pub fn texture(&self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        let mut g = self.inner.relock();
        for (u, r) in std::mem::take(&mut g.ready) {
            let slot = match r {
                Ok(c) => Slot::Ready(ctx.load_texture(format!("cover-{u}"), egui::ColorImage::from_rgba_unmultiplied([c.width, c.height], &c.rgba), egui::TextureOptions::LINEAR)),
                Err(e) => {
                    tracing::debug!("pochette indisponible : {e}");
                    Slot::Failed
                }
            };
            g.map.insert(u, slot);
        }
        match g.map.get(url) {
            Some(Slot::Ready(t)) => return Some(t.clone()),
            Some(_) => return None,
            None => {}
        }
        if g.map.len() > 400 {
            g.map.retain(|_, s| matches!(s, Slot::Loading)); // borne la mémoire : les pochettes reviendront si besoin
        }
        g.map.insert(url.to_string(), Slot::Loading);
        let (inner, ctx, gate, u) = (self.inner.clone(), ctx.clone(), self.gate.clone(), url.to_string());
        self.rt.spawn(async move {
            let _permit = gate.acquire_owned().await.ok();
            let r = cover::fetch(&u).await;
            inner.relock().ready.push((u, r));
            ctx.request_repaint();
        });
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shrink_averages_areas() {
        // 4x2 : moitié gauche noire, moitié droite blanche → 2x2 (n=2)
        let mut img = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            for x in 2..4 {
                img[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let (w, h, out) = super::shrink(&img, 4, 2, 2);
        assert_eq!((w, h), (2, 2));
        assert_eq!(&out[0..4], &[0, 0, 0, 0]);
        assert_eq!(&out[4..8], &[255, 255, 255, 255]);
        assert_eq!(super::shrink(&[], 0, 0, 2).2.len(), 16, "image vide : pas de panique");
    }

    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn red() -> Cover {
        Cover { width: 2, height: 2, rgba: [255, 0, 0, 255].repeat(4) }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_download_per_track_shared_by_all_windows() {
        let n = Arc::new(AtomicUsize::new(0));
        let n2 = n.clone();
        let covers = Covers::with_fetcher(
            tokio::runtime::Handle::current(),
            Arc::new(move |_| {
                n2.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Ok(red()) })
            }),
        );
        let ctx = egui::Context::default();
        let mut got = None;
        for _ in 0..100 {
            // « tableau de bord » ET « overlay » interrogent à chaque image
            let a = covers.texture(&ctx, Some("https://x/a.jpg"));
            let b = covers.texture(&ctx, Some("https://x/a.jpg"));
            // la texture peut arriver entre les deux appels : on ne compare pas a et b, on compte seulement les téléchargements
            if a.is_some() || b.is_some() {
                got = a.or(b);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(got.is_some(), "texture reçue");
        assert_eq!(n.load(Ordering::SeqCst), 1, "un seul téléchargement pour deux fenêtres");
        // nouveau morceau → nouveau téléchargement, ancienne texture retirée tout de suite
        assert!(covers.texture(&ctx, Some("https://x/b.jpg")).is_none());
        for _ in 0..100 {
            if covers.texture(&ctx, Some("https://x/b.jpg")).is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(n.load(Ordering::SeqCst), 2);
        // plus de pochette
        assert!(covers.texture(&ctx, None).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn failed_download_is_not_fatal() {
        let covers = Covers::with_fetcher(tokio::runtime::Handle::current(), Arc::new(|_| Box::pin(async { Err("réseau".to_string()) })));
        let ctx = egui::Context::default();
        for _ in 0..5 {
            assert!(covers.texture(&ctx, Some("https://x/a.jpg")).is_none());
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
}
