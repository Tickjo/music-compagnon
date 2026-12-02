// page/twitch.js — monde MAIN (twitch.tv). Configuration de page/video.js pour Twitch.
//
// Twitch n'expose pas de « morceau » : on affiche ce que tu regardes. Titre = titre du direct (ou de la rediffusion), « artiste » = la chaîne.
// Sources (aucune API Twitch, aucune clé, aucun compte) : adresse de la page (nom de la chaîne), titre de l'onglet, élément de la page
// `[data-a-target="stream-title"]`, et l'élément <video> standard (lecture, position pour les rediffusions, volume).
// Pochette d'un direct : miniature publique de la chaîne (static-cdn.jtvnw.net/previews-ttv/live_user_<chaîne>-440x248.jpg).
// Suivant / précédent n'existent pas sur Twitch : ces commandes répondent une erreur explicite.
(function () {
  'use strict';
  const q = (sel) => { try { return document.querySelector(sel); } catch (e) { return null; } };
  const clean = (s) => (s ? String(s).replace(/\s+/g, ' ').trim() : '') || null;
  const NOT_CHANNELS = new Set(['directory', 'videos', 'settings', 'subscriptions', 'wallet', 'inventory', 'drops', 'downloads', 'turbo', 'friends', 'moderator', 'u', 'p', 'search', 'popout', 'embed', 'clip', 'following', 'jobs', 'store']);

  function page() {
    const seg = location.pathname.split('/').filter(Boolean);
    if (seg[0] === 'videos' && /^\d+$/.test(seg[1] || '')) return { kind: 'vod', id: seg[1] };
    if (seg[0] && /^[A-Za-z0-9_]{1,25}$/.test(seg[0]) && !NOT_CHANNELS.has(seg[0].toLowerCase())) return { kind: 'channel', login: seg[0].toLowerCase() };
    return null;
  }

  window.__MO_VIDEO__({
    provider: 'twitch',
    label: 'Twitch',
    noPlayerError: 'no_twitch_tab',
    video: () => q('.video-player video') || q('video'),
    track(md, media) {
      const pg = page();
      if (!pg || !media) return null;
      let artist = null;
      const t = (clean(document.title) || '').replace(/\s*[-|]\s*Twitch\s*$/i, '');
      if (pg.kind === 'channel') artist = t && !/\s-\s/.test(t) ? clean(t) : pg.login;
      const streamTitle = clean(q('[data-a-target="stream-title"]') && q('[data-a-target="stream-title"]').textContent);
      const title = streamTitle || clean(md && md.title) || (pg.kind === 'channel' ? `${artist || pg.login} en direct` : t || null);
      const live = pg.kind === 'channel' || !isFinite(media.duration);
      let cover = null;
      if (pg.kind === 'channel') cover = `https://static-cdn.jtvnw.net/previews-ttv/live_user_${pg.login}-440x248.jpg`;
      const url = pg.kind === 'channel' ? `https://www.twitch.tv/${pg.login}` : `https://www.twitch.tv/videos/${pg.id}`;
      return { title, artist: artist || (md && clean(md.artist)), cover, live, url };
    },
    control: {
      toggle(target) {
        const b = q('[data-a-target="player-play-pause-button"]');
        if (b) { b.click(); return true; }
        return false; // sinon : repli sur video.play()/pause() dans le moteur
      },
    },
    diag: () => ({ page: page(), titreDirect: !!q('[data-a-target="stream-title"]'), boutonLecture: !!q('[data-a-target="player-play-pause-button"]') }),
  });
})();
