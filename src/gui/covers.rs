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
                    }
                    Err(e) => tracing::debug!("pochette indisponible : {e}"),
                }
            }
        g.tex.clone()
    }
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
