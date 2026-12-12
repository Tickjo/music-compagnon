// page/youtube.js — monde MAIN (youtube.com et music.youtube.com). Configuration de page/video.js pour YouTube.
//
// Sources, toutes exposées par la page elle-même (aucune API YouTube / Google, aucune clé, aucun compte) :
//   • lecteur `#movie_player` : getVideoData() (titre, chaîne, identifiant de vidéo) et classe `ad-showing` pendant une publicité ;
//   • Media Session du navigateur (titre / artiste / pochette, notamment sur YouTube Music) ;
//   • l'élément <video> standard (lecture, position, durée, volume).
// Suivant / précédent : boutons du lecteur de la page (.ytp-next-button / .ytp-prev-button ; YouTube Music : .next-button / .previous-button),
// utilisés seulement s'ils sont visibles ; sinon la commande répond une erreur explicite.
(function () {
  'use strict';
  const isMusic = location.hostname === 'music.youtube.com';
  const q = (sel) => { try { return document.querySelector(sel); } catch (e) { return null; } };
  const player = () => document.getElementById('movie_player');
  const videoData = () => { const p = player(); return p && typeof p.getVideoData === 'function' ? p.getVideoData() : null; };
  const visible = (el) => !!el && (el.offsetParent !== null || (el.getClientRects && el.getClientRects().length > 0)) && el.getAttribute('aria-disabled') !== 'true' && !el.disabled;
  const clean = (s) => (s ? String(s).replace(/\s+/g, ' ').trim() : '') || null;

  window.__MO_VIDEO__({
    provider: 'youtube',
    label: 'YouTube',
    noPlayerError: 'no_youtube_tab',
    video: () => q('#movie_player video.html5-main-video') || q('video.html5-main-video') || (isMusic ? q('ytmusic-player video') || q('video') : null),
    track(md) {
      const vd = videoData();
      const p = player();
      const onWatch = isMusic || /^\/(watch|shorts|live|embed)\b/.test(location.pathname);
      let title = null, artist = null, cover = null, album = null, url = null;
      if (onWatch) {
        // youtube.com : la Media Session est mise à jour avec retard après un changement de vidéo (on y verrait le titre de la
        // précédente avec la miniature de la nouvelle) ; le lecteur, lui, est toujours à jour. YouTube Music : l'inverse
        // (son lecteur donne le titre de la vidéo, pas celui du morceau).
        if (isMusic) {
          title = clean(md && md.title) || clean(vd && vd.title);
          artist = clean(md && md.artist) || clean(vd && vd.author);
        } else {
          title = clean(vd && vd.title) || clean(md && md.title);
          artist = clean(vd && vd.author) || clean(md && md.artist);
        }
        album = clean(md && md.album);
        const id = vd && vd.video_id && /^[\w-]{6,20}$/.test(vd.video_id) ? vd.video_id : null;
        if (id) { cover = `https://i.ytimg.com/vi/${id}/hqdefault.jpg`; url = `https://${isMusic ? 'music' : 'www'}.youtube.com/watch?v=${id}`; }
      }
      const live = !!(vd && vd.isLive);
      const ad = !!(p && p.classList && (p.classList.contains('ad-showing') || p.classList.contains('ad-interrupting')));
      return { title, artist, album, cover, url, live, ad };
    },
    // Lance une vidéo précise à la seconde donnée : par le lecteur de la page (sans recharger), sinon en ouvrant son adresse.
    open(videoId, start) {
      const p = player();
      if (p && typeof p.loadVideoById === 'function') { p.loadVideoById({ videoId, startSeconds: start }); return true; }
      location.assign(`https://${isMusic ? 'music' : 'www'}.youtube.com/watch?v=${videoId}&t=${Math.floor(start)}s`);
      return true;
    },
    control: {
      next() {
        const b = q(isMusic ? 'ytmusic-player-bar .next-button' : '.ytp-next-button');
        if (visible(b)) { b.click(); return true; }
        const p = player();
        if (p && typeof p.nextVideo === 'function') { p.nextVideo(); return true; }
        return false;
      },
      prev(before) {
        // Plus de 3 s écoulées : « précédent » revient au début (comme sur YouTube) ; sinon vidéo précédente de la liste.
        const m = q('#movie_player video.html5-main-video') || q('video');
        if (m && before && before.position > 3) { m.currentTime = 0; return true; }
        const b = q(isMusic ? 'ytmusic-player-bar .previous-button' : '.ytp-prev-button');
        if (visible(b)) { b.click(); return true; }
        const p = player();
        if (p && typeof p.previousVideo === 'function') { p.previousVideo(); return true; }
        if (m) { m.currentTime = 0; return true; }
        return false;
      },
      setVolume(v) {
        const p = player();
        if (p && typeof p.setVolume === 'function') { p.setVolume(Math.round(v * 100)); if (v > 0 && typeof p.unMute === 'function') p.unMute(); }
      },
    },
    diag: () => ({ lecteur: !!player(), donnees: videoData(), musique: isMusic, boutons: { suivant: visible(q('.ytp-next-button')), precedent: visible(q('.ytp-prev-button')) } }),
  });
})();
