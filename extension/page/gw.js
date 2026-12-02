// page/gw.js — monde MAIN (page deezer.com)
// Récupère les playlists du compte via la session déjà ouverte dans l'onglet.
//
// ⚠️ IMPORTANT : ceci utilise la passerelle interne du site web de Deezer (gw-light.php),
// la même que celle appelée par le site lui-même quand tu navigues. Elle n'est PAS documentée
// officiellement : Deezer peut la modifier sans préavis, et son usage hors du site peut sortir
// du cadre des conditions d'utilisation. Les appels sont faits depuis ta propre session, à ta
// demande (ouverture du menu Playlists), jamais en boucle.
// Aucun mot de passe n'est demandé ni lu ; les cookies de session restent dans le navigateur.
//
// Si les playlists ne s'affichent plus après une mise à jour de Deezer, ouvre la console (F12)
// sur deezer.com et cherche les messages "[MusicOverlay][gw]".

(function () {
  'use strict';
  const TAG = '[MusicOverlay][gw]';
  const GW = 'https://www.deezer.com/ajax/gw-light.php';
  const TOKEN_TTL_MS = 10 * 60 * 1000;

  let session = null; // { token, userId, lovedId, ts }

  async function call(method, token, body) {
    const url = `${GW}?method=${encodeURIComponent(method)}&input=3&api_version=1.0&api_token=${encodeURIComponent(token || '')}`;
    const res = await fetch(url, {
      method: 'POST',
      credentials: 'include',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body || {}),
    });
    if (!res.ok) throw new Error(`HTTP ${res.status} sur ${method}`);
    const json = await res.json();
    const err = json && json.error;
    const hasErr = err && (Array.isArray(err) ? err.length > 0 : Object.keys(err).length > 0);
    if (hasErr) {
      const e = new Error(`Erreur Deezer sur ${method}: ${JSON.stringify(err)}`);
      e.deezerError = err;
      throw e;
    }
    return json.results;
  }

  async function getSession(force) {
    if (!force && session && Date.now() - session.ts < TOKEN_TTL_MS) return session;
    const r = await call('deezer.getUserData', '', {});
    const userId = r && r.USER && r.USER.USER_ID;
    if (!r || !r.checkForm) throw new Error('Jeton de session introuvable (Deezer a peut-être changé son format).');
    if (!userId || String(userId) === '0') throw new Error('Non connecté à Deezer dans cet onglet.');
    session = { token: r.checkForm, userId: String(userId), lovedId: r.USER.LOVEDTRACKS_ID ? String(r.USER.LOVEDTRACKS_ID) : null, ts: Date.now() };
    return session;
  }

  // Rejoue une fois avec un jeton neuf si le jeton a expiré.
  async function withSession(fn) {
    try {
      return await fn(await getSession(false));
    } catch (e) {
      if (e && e.deezerError && /TOKEN/i.test(JSON.stringify(e.deezerError))) return fn(await getSession(true));
      throw e;
    }
  }

  const img = (type, hash, size) =>
    hash ? `https://cdn-images.dzcdn.net/images/${type || 'cover'}/${hash}/${size}x${size}-000000-80-0-0.jpg` : null;

  async function getPlaylists() {
    return withSession(async (s) => {
      const r = await call('deezer.pageProfile', s.token, { user_id: s.userId, tab: 'playlists', nb: 200 });
      const data = (r && r.TAB && r.TAB.playlists && r.TAB.playlists.data) || [];
      const items = data.map((p) => ({
        id: String(p.PLAYLIST_ID),
        title: p.TITLE || 'Playlist',
        cover: img(p.PICTURE_TYPE || 'playlist', p.PLAYLIST_PICTURE, 250),
        count: Number(p.NB_SONG) || 0,
      }));
      if (s.lovedId) items.unshift({ id: s.lovedId, title: 'Titres favoris', cover: null, count: 0, loved: true });
      return items;
    });
  }

  async function getTracks(playlistId) {
    return withSession(async (s) => {
      const r = await call('playlist.getSongs', s.token, { playlist_id: String(playlistId), nb: 500, start: 0 });
      const data = (r && r.data) || [];
      return data.map((t) => ({
        id: String(t.SNG_ID),
        title: t.SNG_TITLE + (t.VERSION ? ` ${t.VERSION}` : ''),
        artist: t.ART_NAME || '',
        album: t.ALB_TITLE || '',
        cover: img('cover', t.ALB_PICTURE, 120),
        duration: Number(t.DURATION) || 0,
      }));
    });
  }

  Object.defineProperty(window, Symbol.for('musicoverlay.gw'), {
    value: Object.freeze({ getPlaylists, getTracks }),
    enumerable: false,
  });
  console.debug(TAG, 'prêt');
})();
