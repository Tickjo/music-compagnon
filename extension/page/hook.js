// page/hook.js — monde MAIN (page deezer.com), chargé à document_start
//
//  1. Capture ce que le lecteur Deezer expose : gestionnaires Media Session (play, pause, nexttrack…),
//     setPositionState, éléments média créés par `new Audio()` (non présents dans le DOM).
//  2. Envoie l'état RÉEL du lecteur chaque seconde : titre, pochette, position, durée, lecture, volume.
//     Chaque donnée a plusieurs sources, de la plus fiable à la moins fiable, et la source utilisée est
//     indiquée dans `diag` (visible dans Minecraft : Paramètres > Deezer).
//  3. Exécute les commandes du mod et RÉPOND avec le résultat vérifié : une commande n'est confirmée que si
//     l'état du lecteur a réellement changé. Aucune navigation / rechargement de la page.
//
// Dérivé de l'ancien projet (Media Session + lecture de la barre de progression du DOM + textes « 1:23 »).
// Debug : console (F12) sur deezer.com → `__MO_DIAG__()` affiche tout ce que le script voit du lecteur.

(function () {
  'use strict';
  if (window.__MO_HOOKED__) return;
  window.__MO_HOOKED__ = true;

  const HOOK_VERSION = '1.14.4';
  const TAG = '[MusicOverlay]';
  const CH_PAGE = '__MO_PAGE__';
  const CH_CMD = '__MO_CMD__';
  const STATE_EVERY_MS = 1000;

  const handlers = Object.create(null);
  const medias = new Set();          // éléments <audio>/<video> vus via play()
  let lastPlayed = null;             // dernier élément média dont play() a été appelé
  let posState = null;               // dernier navigator.mediaSession.setPositionState()

  // ── 1. Captures ──────────────────────────────────────────────────────────
  try {
    const ms = navigator.mediaSession;
    if (ms) {
      const origHandler = ms.setActionHandler.bind(ms);
      ms.setActionHandler = function (action, handler) {
        if (typeof handler === 'function') handlers[action] = handler; else delete handlers[action];
        return origHandler(action, handler);
      };
      if (typeof ms.setPositionState === 'function') {
        const origPos = ms.setPositionState.bind(ms);
        ms.setPositionState = function (st) {
          posState = st && isFinite(st.duration) ? { duration: st.duration, position: st.position || 0, rate: st.playbackRate || 1, ts: Date.now() } : null;
          return origPos(st);
        };
      }
    }
  } catch (e) { /* ignore */ }

  try {
    const origPlay = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function () { medias.add(this); lastPlayed = this; return origPlay.apply(this, arguments); };
  } catch (e) { /* ignore */ }

  const post = (payload) => {
    try { window.postMessage({ channel: CH_PAGE, payload }, window.location.origin); } catch (e) { /* ignore */ }
  };
  const reply = (id, ok, error, extra) => post(Object.assign({ kind: 'result', id, ok, error: error || null }, extra || {}));
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  async function waitFor(fn, timeoutMs, stepMs) {
    const end = Date.now() + timeoutMs;
    for (;;) {
      let v = null;
      try { v = fn(); } catch (e) { /* ignore */ }
      if (v) return v;
      if (Date.now() > end) return null;
      await sleep(stepMs || 150);
    }
  }

  // ── Utilitaires DOM ──────────────────────────────────────────────────────
  const TIME_RE = /^-?\d{1,2}:\d{2}(:\d{2})?$/;
  function parseTime(s) {
    const neg = s.startsWith('-');
    const parts = s.replace('-', '').split(':').map(Number);
    const sec = parts.reduce((a, p) => a * 60 + p, 0);
    return neg ? -sec : sec;
  }

  function visible(el) {
    const r = el.getBoundingClientRect();
    return r.width > 0 || r.height > 0;
  }

  function inPlayerZone(el) {
    const r = el.getBoundingClientRect();
    return visible(el) && r.top > window.innerHeight * 0.7;
  }

  const lbl = (el) => ((el.getAttribute('aria-label') || el.getAttribute('title') || '') + '').trim().toLowerCase();

  function mediaCandidates() {
    const all = new Set(medias);
    document.querySelectorAll('audio, video').forEach((e) => all.add(e));
    return [...all].filter((el) => isFinite(el.duration) && el.duration > 0);
  }

  /** Élément réellement utilisé par le lecteur : celui qui joue ; en pause, le dernier lancé (pas un élément oublié). */
  function pickMedia() {
    const els = mediaCandidates();
    const live = els.find((el) => !el.paused && !el.ended);
    if (live) return live;
    if (lastPlayed && els.includes(lastPlayed)) return lastPlayed;
    if (posState) {
      const m = els.find((el) => Math.abs(el.currentTime - posState.position) < 3);
      if (m) return m;
    }
    return els[0] || null;
  }

  function bigArtwork(url) {
    if (!url) return null;
    return url.replace(/\/\d+x\d+(-[^/]*)?\.(jpg|jpeg|png|webp)/i, '/500x500-000000-80-0-0.jpg');
  }

  function readSlider(el) {
    const num = (a, b) => { const v = parseFloat(el.getAttribute(a) ?? b); return v; };
    const min = num('aria-valuemin', el.min ?? 0) || 0;
    const max = num('aria-valuemax', el.max);
    const now = num('aria-valuenow', el.value);
    return { el, min, max, now, label: lbl(el) };
  }

  function sliders() {
    return [...document.querySelectorAll('[role="slider"], input[type="range"]')].filter(inPlayerZone).map(readSlider)
      .filter((s) => isFinite(s.now) && isFinite(s.max) && s.max > s.min);
  }

  /** Sépare barre de progression (grande plage, ≈ durée) et curseur de volume (plage 0–1 ou 0–100). */
  function classify(list, durationHint) {
    let progress = null, volume = null;
    for (const s of list) {
      if (/volume|son\b|sound/.test(s.label)) { volume = volume || s; continue; }
      if (/progress|position|lecture|seek|time|durée/.test(s.label) && s.max > 30) { progress = progress || s; continue; }
    }
    for (const s of list) {
      if (s === progress || s === volume) continue;
      if (!progress && (s.max > 30 || (durationHint && Math.abs(s.max - durationHint) < 2))) progress = s;
      else if (!volume && s.max <= 100) volume = s;
    }
    return { progress, volume };
  }

  // ── 2. Lecture des données du lecteur ────────────────────────────────────
  function playerButtonState() {
    // « Pause » affiché → ça joue ; « Lecture » affiché → en pause. Libellés EXACTS uniquement :
    // les lignes de titres visibles en bas de l'écran ont des boutons « Écouter <titre> par <artiste> »
    // qui ne doivent JAMAIS être pris pour le bouton du lecteur (ils lancent un autre titre).
    const btns = [...document.querySelectorAll('button[aria-label], [role="button"][aria-label]')].filter(inPlayerZone);
    for (const b of btns) {
      const l = lbl(b);
      if (/^(pause|mettre en pause|mettre la lecture en pause|suspendre)$/.test(l)) return { playing: true, label: l, el: b };
      if (/^(lecture|lire|play|reprendre|reprendre la lecture|mettre en lecture)$/.test(l)) return { playing: false, label: l, el: b };
    }
    return null;
  }

  // Lecteur interne de Deezer (window.dzPlayer) : temps et volume PAR TITRE, dans la page elle-même.
  // Chaque valeur est validée (nombre fini, plage plausible) ; sinon on retombe sur les autres sources.
  function dzCall(name) {
    const p = window.dzPlayer;
    try { return p && typeof p[name] === 'function' ? p[name]() : undefined; } catch (e) { return undefined; }
  }
  function dzTimes() {
    let d = Number(dzCall('getDuration')), c = Number(dzCall('getPosition'));
    if (!isFinite(d) || !isFinite(c) || d <= 0 || c < 0) return null;
    if (d > 20000) { d /= 1000; c /= 1000; }        // millisecondes → secondes
    if (c > d + 2) return null;
    return { current: Math.min(c, d), total: d, src: 'dz' };
  }
  function dzVolume() {
    const v = Number(dzCall('getVolume'));
    if (!isFinite(v) || v < 0) return null;
    const n = v > 1 ? v / 100 : v;
    return n <= 1 ? n : null;
  }

  // Titre courant selon le lecteur interne. Un MP3 envoyé par l'utilisateur (« Mes MP3 », ex. téléchargé depuis YouTube) n'existe pas dans
  // le catalogue : son identifiant est négatif (ou non numérique), Deezer ne met pas à jour la Media Session pour lui (on y verrait
  // donc le titre, l'artiste et la pochette du titre PRÉCÉDENT) et aucune page /track/ n'existe (ni lien, ni recherche utile).
  function dzSong() {
    const cur = dzCall('getCurrentSong') || dzCall('getSongData');
    if (!cur || typeof cur !== 'object') return null;
    const id = cur.SNG_ID ?? cur.id ?? cur.trackId;
    const str = id == null ? '' : String(id);
    const upload = str !== '' && !/^\d{1,15}$/.test(str) ? true : (str !== '' && Number(str) <= 0);
    const text = (v) => (typeof v === 'string' && v.trim() ? v.trim() : null);
    return {
      id: str || null, upload,
      title: text(cur.SNG_TITLE ?? cur.title),
      artist: text(cur.ART_NAME ?? (cur.artist && (cur.artist.name || cur.artist))),
      album: text(cur.ALB_TITLE ?? (cur.album && (cur.album.title || cur.album))),
    };
  }

  // Lien du titre en cours (statut Discord cliquable) : identifiant lu dans le lecteur de Deezer, sinon lien du lecteur,
  // sinon recherche du titre sur Deezer (le lien reste utile).
  function trackUrl(title, artist, song) {
    if (song && song.upload) return null; // MP3 personnel : introuvable sur Deezer, un lien de recherche mènerait à un autre titre
    try {
      const cur = dzCall('getCurrentSong') || dzCall('getSongData');
      const id = cur && (cur.SNG_ID ?? cur.id ?? cur.trackId);
      if (id != null && /^\d{1,15}$/.test(String(id))) return `https://www.deezer.com/track/${id}`;
    } catch (e) { /* ignore */ }
    try {
      const a = [...document.querySelectorAll('a[href*="/track/"]')].filter(inPlayerZone)[0];
      const m = a && /\/track\/(\d{1,15})/.exec(a.getAttribute('href') || '');
      if (m) return `https://www.deezer.com/track/${m[1]}`;
    } catch (e) { /* ignore */ }
    return title ? `https://www.deezer.com/search/${encodeURIComponent([title, artist].filter(Boolean).join(' '))}` : null;
  }

  let trackChangeTs = 0; // instant du dernier changement de titre (le Media Session de l'ancien titre est alors périmé)

  function readTimes(media, playbackState) {
    const dz = dzTimes();
    if (dz) return dz;
    // Media Session : durée et position du titre COURANT (Deezer l'appelle à chaque titre). Prioritaire sur l'élément
    // média, dont currentTime/duration peuvent cumuler plusieurs titres (lecture sans coupure).
    const sessionFresh = posState && posState.duration > 0 && posState.ts >= trackChangeTs - 100 && Date.now() - posState.ts < 600000;
    if (sessionFresh && (!media || Math.abs(media.duration - posState.duration) > 2)) {
      const btnPlaying = (playerButtonState() || {}).playing;
      const guess = playbackState === 'playing' || (playbackState !== 'paused' && ((media && !media.paused) || btnPlaying === true));
      const extra = guess ? (Date.now() - posState.ts) / 1000 * posState.rate : 0;
      return { current: Math.min(posState.duration, posState.position + extra), total: posState.duration, src: 'session' };
    }
    if (media) return { current: media.currentTime, total: media.duration, src: 'media' };
    if (posState && posState.duration > 0 && Date.now() - posState.ts < 600000) {
      const extra = playbackState === 'playing' ? (Date.now() - posState.ts) / 1000 * posState.rate : 0;
      return { current: Math.min(posState.duration, posState.position + extra), total: posState.duration, src: 'session' };
    }
    const prog = classify(sliders(), 0).progress;
    if (prog) return { current: prog.now - prog.min, total: prog.max - prog.min, src: 'slider' };
    const texts = [];
    const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
    let n;
    while ((n = walker.nextNode())) {
      const s = n.nodeValue.trim();
      if (s && TIME_RE.test(s) && n.parentElement && inPlayerZone(n.parentElement)) texts.push(s);
      if (texts.length >= 2) break;
    }
    if (texts.length >= 2) {
      const cur = parseTime(texts[0]);
      const second = parseTime(texts[1]);
      return { current: Math.abs(cur), total: second < 0 ? Math.abs(cur) - second : second, src: 'text' };
    }
    return { current: 0, total: 0, src: 'none' };
  }

  let sample = { key: null, time: -1, movedTs: 0 };
  let staleSince = 0;

  function snapshot() {
    let md = null, playbackState = 'none';
    try { const ms = navigator.mediaSession; if (ms) { md = ms.metadata; playbackState = ms.playbackState || 'none'; } } catch (e) { /* ignore */ }

    let title = md && md.title ? md.title : null;
    let artist = md && md.artist ? md.artist : null;
    let album = md && md.album ? md.album : null;
    let cover = null;
    if (md && md.artwork && md.artwork.length) {
      const best = [...md.artwork].sort((a, b) => (parseInt((b.sizes || '0').split('x')[0], 10) || 0) - (parseInt((a.sizes || '0').split('x')[0], 10) || 0))[0];
      cover = bigArtwork(best && best.src);
    }
    if (!title) {
      const t = document.title.replace(/\s*[|\-–]\s*Deezer.*$/i, '').trim();
      const m = t.match(/^(.+?)\s+[-–·•]\s+(.+)$/);
      if (m) { title = m[1].trim(); artist = artist || m[2].trim(); }
    }

    // Fichier MP3 personnel : le lecteur interne connaît le bon titre (balises du fichier), pas la Media Session (périmée)
    const song = dzSong();
    if (song && song.upload && song.title) {
      title = song.title; artist = song.artist; album = song.album; cover = null;
    } else if (!title && song && song.title) {
      title = song.title; artist = artist || song.artist; album = album || song.album;
    }

    const media = pickMedia();
    const times = readTimes(media, playbackState);
    const now = Date.now();

    // Le temps qui avance prouve la lecture ; réinitialisé à chaque changement de piste
    const key = (title || '') + '\u0000' + (artist || '');
    if (sample.key !== key) { sample = { key, time: times.current, movedTs: now }; trackChangeTs = now; }
    else if (Math.abs(times.current - sample.time) >= (times.src === 'media' ? 0.05 : 0.5)) { sample.time = times.current; sample.movedTs = now; }
    // Source continue (élément média) : 0,9 s sans mouvement = pause. Source à la seconde (barre / texte) : 1,8 s.
    const advancing = times.total > 0 && now - sample.movedTs < (times.src === 'media' ? 900 : 1800);

    const btn = playerButtonState();
    // Sources de l'état de lecture, de la plus à la moins fiable. Le temps qui avance n'est qu'un dernier recours
    // (il met quelques secondes à prouver une pause : source de décalage, donc en dernier).
    // Media Session « en pause » alors qu'un élément média joue réellement depuis plus de 1,2 s : la session est périmée.
    const liveMedia = !!(media && !media.paused && !media.ended);
    if (playbackState === 'paused' && liveMedia) { if (!staleSince) staleSince = now; } else staleSince = 0;
    const sessionStale = staleSince > 0 && now - staleSince > 1200;
    let playing, playSrc;
    if (!sessionStale && (playbackState === 'playing' || playbackState === 'paused')) { playing = playbackState === 'playing'; playSrc = 'session'; }
    else if (media) { playing = !media.paused && !media.ended; playSrc = 'media'; }
    else if (btn) { playing = btn.playing; playSrc = 'button'; }
    else if (advancing) { playing = true; playSrc = 'time'; }
    else { playing = false; playSrc = 'none'; }

    // Volume : curseur de Deezer (priorité : l'interface reste cohérente), sinon élément média
    const vs = classify(sliders(), times.total).volume;
    let volume = null, canVolume = false, volSrc = 'none';
    const dzv = dzVolume();
    if (dzv !== null) { volume = dzv; canVolume = true; volSrc = 'dz'; }
    else if (vs) { volume = (vs.now - vs.min) / (vs.max - vs.min); canVolume = true; volSrc = 'slider'; }
    else if (media) { volume = media.volume; canVolume = true; volSrc = 'media'; }

    const progSlider = classify(sliders(), times.total).progress;
    return {
      provider: 'deezer',
      title, artist, album, cover,
      url: title ? trackUrl(title, artist, song) : null,
      upload: !!(song && song.upload),
      playing: !!title && playing,
      position: times.current,
      duration: times.total,
      volume, canVolume,
      shuffle: shuffleState(),
      canSeek: times.total > 0 && !!(media || handlers.seekto || progSlider),
      diag: `temps=${times.src} lecture=${playSrc}(${playbackState}/${media ? (media.paused ? 'p' : 'l') : '-'}/${btn ? btn.label : '-'}) volume=${volSrc} api=${window.dzPlayer ? 'dzPlayer' : 'absent'} seek=${media ? 'media' : handlers.seekto ? 'session' : progSlider ? 'slider' : 'non'}`,
      hook: HOOK_VERSION,
      ts: now,
    };
  }

  let lastSent = { playing: null, key: null, at: 0 };
  function sendState() {
    const st = snapshot();
    lastSent = { playing: st.playing, key: (st.title || '') + '\u0000' + (st.artist || ''), at: Date.now() };
    post({ kind: 'state', state: st });
  }
  // Échantillonnage rapide (0,3 s) : un changement de lecture / de titre est envoyé tout de suite, sans attendre
  // le cycle d'une seconde (sinon la barre « boucle » côté mod pendant que Deezer est déjà en pause).
  setInterval(() => {
    if (Date.now() - lastSent.at >= STATE_EVERY_MS) return sendState();
    const st = snapshot();
    if (st.playing !== lastSent.playing || (st.title || '') + '\u0000' + (st.artist || '') !== lastSent.key) sendState();
    return undefined;
  }, 300);
  // Événements média (en phase de capture : ils ne remontent pas jusqu'au document) → envoi immédiat
  try {
    ['play', 'playing', 'pause', 'ended', 'seeked', 'emptied', 'loadedmetadata'].forEach((t) =>
      document.addEventListener(t, () => setTimeout(sendState, 30), true));
  } catch (e) { /* ignore */ }
  const soon = (ms) => setTimeout(sendState, ms || 250);

  // ── 3. Actions sur la page ───────────────────────────────────────────────
  const settle = (p) => { try { if (p && typeof p.catch === 'function') p.catch(() => {}); } catch (e) { /* ignore */ } };

  function clickEl(el) {
    el.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, view: window }));
    el.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, cancelable: true, view: window }));
    el.click();
  }

  function findButton(re, notRe, zone) {
    for (const b of document.querySelectorAll('button[aria-label], [role="button"][aria-label]')) {
      const l = lbl(b);
      if (!re.test(l) || (notRe && notRe.test(l))) continue;
      if (zone !== undefined && inPlayerZone(b) !== zone) continue;
      if (visible(b)) return b;
    }
    return null;
  }

  /** Place un curseur à la fraction donnée : <input range> (valeur native) ou curseur personnalisé (clic simulé). */
  function setSliderFraction(s, frac) {
    const el = s.el;
    frac = Math.max(0, Math.min(1, frac));
    if (el.tagName === 'INPUT') {
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      const v = s.min + (s.max - s.min) * frac;
      setter.call(el, String(v));
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
      return;
    }
    const r = el.getBoundingClientRect();
    const x = r.left + r.width * frac, y = r.top + r.height / 2;
    const target = document.elementFromPoint(x, y) || el;
    const base = { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, view: window };
    const ptr = (t, buttons) => new PointerEvent(t, Object.assign({ pointerId: 1, pointerType: 'mouse', isPrimary: true, buttons }, base));
    const mouse = (t, buttons) => new MouseEvent(t, Object.assign({ buttons }, base));
    target.dispatchEvent(ptr('pointerdown', 1)); target.dispatchEvent(mouse('mousedown', 1));
    target.dispatchEvent(ptr('pointermove', 1)); target.dispatchEvent(mouse('mousemove', 1));
    target.dispatchEvent(ptr('pointerup', 0)); target.dispatchEvent(mouse('mouseup', 0)); target.dispatchEvent(mouse('click', 0));
  }

  async function findVolumeSlider() {
    let v = classify(sliders(), 0).volume;
    if (v) return v;
    // Le curseur peut n'apparaître qu'au survol du bouton volume
    const vb = findButton(/volume|son\b|sourdine|mute/, null, true);
    if (vb) {
      ['pointerover', 'mouseover', 'mouseenter'].forEach((t) => vb.dispatchEvent(new MouseEvent(t, { bubbles: true, view: window })));
      v = await waitFor(() => classify(sliders(), 0).volume, 700, 100);
    }
    return v;
  }

  // ── Commandes (chaque résultat est vérifié sur l'état réel) ──────────────
  async function verifyPlaying(want, ms) {
    return !!(await waitFor(() => snapshot().playing === want, ms || 2500, 200));
  }

  /** Vérité terrain de la lecture : l'élément média réel quand il existe. La Media Session et le libellé du bouton peuvent rester
   *  périmés quelques secondes ; s'y fier faisait croire à tort qu'une commande avait échoué et en lançait une 2e (qui inversait). */
  function truePlaying() {
    const m = pickMedia();
    if (m) return !m.paused && !m.ended;
    return snapshot().playing;
  }

  async function cmdPlayPause(id, want /* true=play, false=pause, null=toggle */) {
    const cur = truePlaying();
    const target = want === null ? !cur : want;
    if (cur === target) return reply(id, true);
    const tries = [
      () => { const h = target ? handlers.play : handlers.pause; if (h) { h({ action: target ? 'play' : 'pause' }); return true; } return false; },
      () => { const b = playerButtonState(); if (b && (pickMedia() || b.playing !== target)) { clickEl(b.el); return true; } return false; },
      () => { const m = pickMedia(); if (m) { if (target) settle(m.play()); else m.pause(); return true; } return false; },
    ];
    let attempted = false;
    for (const t of tries) {
      // Avant CHAQUE essai : l'essai précédent a peut-être abouti avec retard. En lancer un autre inverserait la lecture.
      if (truePlaying() === target) { soon(50); return reply(id, true); }
      let did = false;
      try { did = t(); } catch (e) { /* ignore */ }
      if (!did) continue;
      attempted = true;
      if (await waitFor(() => truePlaying() === target, 1500, 100)) { soon(50); return reply(id, true); }
    }
    if (truePlaying() === target) { soon(50); return reply(id, true); }
    return reply(id, false, attempted ? 'state_unchanged' : 'no_player');
  }

  async function cmdSkip(id, next) {
    const before = snapshot();
    const h = next ? handlers.nexttrack : handlers.previoustrack;
    let did = false;
    if (h) { h({ action: next ? 'nexttrack' : 'previoustrack' }); did = true; }
    else {
      const b = findButton(next ? /suivant|next/ : /précédent|precedent|previous|prev/, null, true);
      if (b) { clickEl(b); did = true; }
    }
    if (!did) return reply(id, false, next ? 'no_next_control' : 'no_prev_control');
    const changed = await waitFor(() => { const s = snapshot(); return s.title !== before.title || s.artist !== before.artist || s.position < before.position - 2; }, 3500, 200);
    soon(50);
    return changed ? reply(id, true) : reply(id, false, 'state_unchanged');
  }

  async function cmdSeek(id, seconds) {
    const s0 = snapshot();
    if (!(s0.duration > 0)) return reply(id, false, 'cannot_seek');
    const target = Math.max(0, Math.min(s0.duration - 1, seconds));
    const media = pickMedia();
    const prog = classify(sliders(), s0.duration).progress;
    if (handlers.seekto) handlers.seekto({ action: 'seekto', seekTime: target });
    else if (prog) setSliderFraction(prog, target / s0.duration);
    else if (media) media.currentTime = target;
    else return reply(id, false, 'cannot_seek');
    const ok = await waitFor(() => Math.abs(snapshot().position - target) < 4, 2500, 200);
    soon(50);
    return ok ? reply(id, true) : reply(id, false, 'seek_not_applied');
  }

  async function cmdVolume(id, value) {
    const p = window.dzPlayer;
    if (p && typeof p.setVolume === 'function' && dzVolume() !== null) {
      try { settle(p.setVolume(value)); } catch (e) { /* on essaie les autres méthodes */ }
      const done = await waitFor(() => { const v = dzVolume(); return v !== null && Math.abs(v - value) < 0.08; }, 900, 100);
      if (done) { soon(50); return reply(id, true); }
    }
    const vs = await findVolumeSlider();
    const media = pickMedia();
    if (vs) setSliderFraction(vs, value);
    else if (media) media.volume = Math.max(0, Math.min(1, value));
    else return reply(id, false, 'cannot_set_volume');
    const ok = await waitFor(() => { const s = snapshot(); return s.canVolume && s.volume !== null && Math.abs(s.volume - value) < 0.08; }, 2000, 200);
    soon(50);
    return ok ? reply(id, true) : reply(id, false, 'volume_not_applied');
  }

  // ── Lancer un titre SANS naviguer ni recharger la page ───────────────────
  // Méthode : l'objet lecteur que Deezer expose lui-même dans la page (`window.dzPlayer`), appelé exactement
  // comme le fait le site quand tu cliques sur un titre. AUCUNE navigation, AUCUN clic simulé sur la liste,
  // AUCUN history.pushState : les essais précédents (navigation interne + clic sur la ligne) cassaient le routeur
  // de Deezer (rechargements en boucle, titres qui changent seuls) et sont supprimés.
  // Si le lecteur n'est pas exposé ou refuse l'appel, on le dit (code d'erreur) au lieu de bricoler la page.
  const norm = (x) => String(x || '').toLowerCase().replace(/\s+/g, ' ').trim();
  let playBusy = false;
  // Égalité, ou l'un est le début de l'autre (« Titre » / « Titre (Remix) ») ; jamais une simple inclusion (« A » dans « Autre »).
  function sameTitle(a, b) {
    a = norm(a); b = norm(b);
    if (a === b) return true;
    const [short, long] = a.length <= b.length ? [a, b] : [b, a];
    return short.length >= 4 && long.startsWith(short);
  }

  function playerApiInfo() {
    const p = window.dzPlayer;
    if (!p) return null;
    const names = (o) => { const r = new Set(); try { for (let x = o; x && x !== Object.prototype; x = Object.getPrototypeOf(x)) Object.getOwnPropertyNames(x).forEach((k) => { try { if (typeof o[k] === 'function') r.add(k); } catch (e) { /* ignore */ } }); } catch (e) { /* ignore */ } return [...r].sort(); };
    return { methodes: names(p), control: p.control ? names(p.control) : null };
  }

  // Mode aléatoire de Deezer. D'abord par le lecteur (on lui donne l'état voulu : sans risque s'il l'a déjà), sinon par le
  // bouton, seulement s'il dit clairement dans quel état il est : un clic à l'aveugle pourrait faire l'inverse.
  function shuffleButton() {
    try {
      const btn = [...document.querySelectorAll('button[aria-label], [role="button"][aria-label]')]
        .find((b) => inPlayerZone(b) && /aléatoire|shuffle/.test(lbl(b)));
      if (!btn) return null;
      const attr = btn.getAttribute('aria-pressed') ?? btn.getAttribute('aria-checked');
      const l = lbl(btn);
      const on = attr === 'true' ? true : attr === 'false' ? false
        : /^(désactiver|disable|turn off)/.test(l) ? true : /^(activer|enable|turn on)/.test(l) ? false : null;
      return { btn, on };
    } catch (e) { console.warn(TAG, 'shuffle', e); return null; }
  }

  function shuffleState() {
    const p = window.dzPlayer;
    if (p) {
      for (const n of ['isShuffle', 'getShuffle']) {
        try { if (typeof p[n] === 'function' && typeof p[n]() === 'boolean') return p[n](); } catch (e) { /* essai suivant */ }
      }
      if (typeof p.shuffle === 'boolean') return p.shuffle;
    }
    const b = shuffleButton();
    return b ? b.on : null;
  }

  function setShuffle(want) {
    const p = window.dzPlayer;
    if (shuffleState() === want) return true;
    for (const target of [p, p && p.control]) {
      if (!target || typeof target.setShuffle !== 'function') continue;
      try { settle(target.setShuffle(want)); return true; } catch (e) { console.warn(TAG, 'setShuffle', e); }
    }
    const b = shuffleButton();
    if (!b || b.on === null || b.on === want) return !!b && b.on === want;
    clickEl(b.btn);
    return true;
  }

  async function cmdShuffle(id, want) {
    const before = shuffleState();
    const target = typeof want === 'boolean' ? want : before === null ? null : !before;
    if (target === null) {
      // état illisible : seul le bouton de Deezer peut l'inverser
      const b = shuffleButton();
      if (!b) return reply(id, false, 'cannot_shuffle');
      clickEl(b.btn);
    } else if (!setShuffle(target)) return reply(id, false, 'cannot_shuffle');
    else if (shuffleState() !== null && !(await waitFor(() => shuffleState() === target, 1500, 100))) return reply(id, false, 'state_unchanged');
    soon(100);
    return reply(id, true);
  }

  async function cmdPlayTarget(id, kind, targetId, trackId, shuffle) {
    if (playBusy) return reply(id, false, 'busy');
    playBusy = true;
    try {
      const p = window.dzPlayer;
      if (!p || typeof p.play !== 'function') return reply(id, false, 'no_page_api');
      const before = snapshot();
      let index = 0, expected = null;
      if (kind === 'playlist' && (trackId || shuffle)) {
        const api = gw();
        if (!api) return reply(id, false, 'gw_unavailable');
        let list;
        try { list = await api.getTracks(targetId); } catch (e) { return reply(id, false, 'track_not_found_in_playlist'); }
        if (shuffle && !trackId) {
          if (!list.length) return reply(id, false, 'track_not_found_in_playlist');
          index = Math.floor(Math.random() * list.length); // départ aléatoire
        } else {
          index = list.findIndex((t) => String(t.id) === String(trackId));
          if (index < 0) return reply(id, false, 'track_not_found_in_playlist');
        }
        expected = list[index].title;
      }
      const arg = kind === 'track' ? { type: 'track', id: String(targetId) } : { type: 'playlist', id: String(targetId), index };
      try { settle(p.play(arg)); } catch (e) { console.warn(TAG, 'dzPlayer.play a levé une erreur', e); return reply(id, false, 'player_api_failed'); }
      const started = await waitFor(() => {
        const s = snapshot();
        if (!s.title) return false;
        if (expected) return sameTitle(s.title, expected);
        return s.title !== before.title || s.artist !== before.artist;
      }, 7000, 250);
      soon(300);
      if (started && shuffle) {
        if (setShuffle(true)) await sleep(400); // le temps que Deezer réordonne la file, relue juste après
        else console.warn(TAG, 'mode aléatoire introuvable', playerApiInfo());
      }
      if (started) return reply(id, true);
      console.warn(TAG, 'dzPlayer.play appelé mais le titre n\'a pas changé', { arg, api: playerApiInfo() });
      return reply(id, false, 'player_api_failed');
    } finally {
      playBusy = false;
    }
  }

  // ── File d'attente (« liste de lecture actuelle ») ─────────────────────
  // Identifiant réservé « 0 » : jamais un vrai identifiant de playlist Deezer. Lecture dans le lecteur interne de la page
  // (même objet que pour play()), sans appel réseau. Les noms de méthodes internes de Deezer ne sont pas documentés :
  // plusieurs sont essayés, et si aucun ne répond on le dit clairement (queue_unavailable) en journalisant ce que le
  // lecteur expose, pour pouvoir corriger.
  const QUEUE_ID = '0';
  const pic = (type, hash, size) => (hash ? `https://cdn-images.dzcdn.net/images/${type}/${hash}/${size}x${size}-000000-80-0-0.jpg` : null);

  function mapQueueItem(t) {
    if (!t || typeof t !== 'object') return null;
    const o = t.data && typeof t.data === 'object' && (t.data.SNG_ID || t.data.id) ? t.data : t; // enveloppe éventuelle
    const id = o.SNG_ID ?? o.id ?? o.trackId;
    const title = o.SNG_TITLE ?? o.title;
    if (id == null || !title) return null;
    const artist = o.ART_NAME ?? (o.artist && (o.artist.name || o.artist)) ?? '';
    const album = o.ALB_TITLE ?? (o.album && (o.album.title || o.album)) ?? '';
    const cover = o.cover || pic('cover', o.ALB_PICTURE ?? (o.album && o.album.cover_hash), 120);
    return {
      id: String(id),
      title: String(title) + (o.VERSION ? ` ${o.VERSION}` : ''),
      artist: typeof artist === 'string' ? artist : '',
      album: typeof album === 'string' ? album : '',
      cover: typeof cover === 'string' ? cover : null,
      duration: Number(o.DURATION ?? o.duration) || 0,
    };
  }

  function readQueue() {
    const p = window.dzPlayer;
    if (!p) return null;
    const asArray = (r) => (Array.isArray(r) ? r : r && typeof r === 'object' ? (r.data || r.tracks || r.list || r.items || null) : null);
    const tries = [];
    for (const n of ['getTrackList', 'getTracklist', 'getQueue', 'getPlaylist', 'getSongs']) tries.push(() => (typeof p[n] === 'function' ? p[n]() : null));
    for (const n of ['trackList', 'tracklist', 'queue']) tries.push(() => p[n]);
    for (const t of tries) {
      try {
        const arr = asArray(t());
        if (Array.isArray(arr) && arr.length) {
          const items = arr.map(mapQueueItem).filter(Boolean);
          if (items.length) return items;
        }
      } catch (e) { /* essai suivant */ }
    }
    return null;
  }

  // Aller à un titre de la file SANS la quitter (lancer le titre seul la remplacerait par ce seul titre) :
  // d'abord le saut direct du lecteur, sinon « suivant » / « précédent » jusqu'à lui.
  const MAX_STEPS = 80;
  function queueIndex(p, items) {
    const playing = snapshot().title;
    const n = typeof p.getTrackListIndex === 'function' ? p.getTrackListIndex() : null;
    if (Number.isInteger(n) && items[n] && sameTitle(items[n].title, playing)) return n;
    let current = null;
    try { current = mapQueueItem(p.getCurrentSong()); } catch (e) { /* pas exposé */ }
    const byId = current ? items.findIndex((t) => t.id === current.id) : -1;
    return byId >= 0 ? byId : items.findIndex((t) => sameTitle(t.title, playing));
  }

  async function cmdQueueJump(id, trackId) {
    if (playBusy) return reply(id, false, 'busy');
    playBusy = true;
    try {
      const p = window.dzPlayer;
      const items = readQueue();
      if (!p || !items) return reply(id, false, 'queue_unavailable');
      const target = items.findIndex((t) => t.id === String(trackId));
      if (target < 0) return reply(id, false, 'track_not_found_in_playlist');
      const there = () => sameTitle(snapshot().title, items[target].title);
      const done = () => { soon(300); return reply(id, true); };
      if (typeof p.playTrackAtIndex === 'function') {
        try { settle(p.playTrackAtIndex(target)); } catch (e) { console.warn(TAG, 'playTrackAtIndex', e); }
        if (await waitFor(there, 3000, 100)) return done();
      }
      for (let step = 0; step < MAX_STEPS; step++) {
        const at = queueIndex(p, items);
        if (at === target) return done();
        if (at < 0 || Math.abs(target - at) > MAX_STEPS) break;
        const next = target > at;
        const before = snapshot();
        const h = next ? handlers.nexttrack : handlers.previoustrack;
        const button = h ? null : findButton(next ? /suivant|next/ : /précédent|precedent|previous|prev/, null, true);
        if (h) h({ action: next ? 'nexttrack' : 'previoustrack' });
        else if (button) clickEl(button);
        else break;
        // « précédent » peut seulement revenir au début du titre : on recommence alors, sans compter sur un changement
        const moved = await waitFor(() => { const s = snapshot(); return s.title !== before.title || s.position < before.position - 2; }, 3500, 100);
        if (!moved) break;
      }
      return reply(id, false, 'queue_unavailable');
    } finally {
      playBusy = false;
    }
  }

  // ── Routage des commandes ────────────────────────────────────────────────
  function gw() { return window[Symbol.for('musicoverlay.gw')]; }

  // Une même commande (même id) n'est exécutée qu'une fois, même si le script est présent en double dans la page
  // (extension rechargée sans recharger l'onglet) : sinon « suivant » saute deux titres.
  const SEEN = Symbol.for('musicoverlay.cmdseen');
  // Seulement pendant 3 s : les identifiants repartent de zéro à chaque lancement de l'application, un identifiant déjà
  // vu il y a longtemps est une NOUVELLE commande (sinon « précédent / suivant » ne feraient plus rien après un redémarrage).
  function firstTime(id) {
    if (!id) return true;
    const now = Date.now();
    const seen = window[SEEN] || (window[SEEN] = new Map());
    for (const [k, t] of seen) if (now - t > 3000) seen.delete(k);
    if (seen.has(id)) return false;
    seen.set(id, now);
    return true;
  }

  async function run(cmd) {
    const id = cmd.id;
    if (!firstTime(id)) return undefined;
    switch (cmd.action) {
      case 'play': return cmdPlayPause(id, true);
      case 'pause': return cmdPlayPause(id, false);
      case 'toggle': return cmdPlayPause(id, null);
      case 'next': return cmdSkip(id, true);
      case 'prev': return cmdSkip(id, false);
      case 'seek': return cmdSeek(id, cmd.seconds);
      case 'volume': return cmdVolume(id, cmd.value);
      case 'shuffle': return cmdShuffle(id, cmd.on);
      case 'playTrack': return cmdPlayTarget(id, 'track', cmd.trackId, null);
      case 'playPlaylist':
        if (cmd.playlistId === QUEUE_ID) return cmd.trackId ? cmdQueueJump(id, cmd.trackId) : reply(id, false, 'queue_unavailable');
        return cmdPlayTarget(id, 'playlist', cmd.playlistId, cmd.trackId || null, cmd.shuffle === true);
      case 'getPlaylists': {
        const api = gw();
        if (!api) return reply(id, false, 'gw_unavailable');
        try { post({ kind: 'playlists', items: await api.getPlaylists() }); reply(id, true); }
        catch (e) { console.warn(TAG, 'getPlaylists', e); reply(id, false, String((e && e.message) || e)); }
        return undefined;
      }
      case 'getTracks': {
        if (cmd.playlistId === QUEUE_ID) {
          const items = readQueue();
          if (!items) { console.warn(TAG, 'file d\'attente introuvable', playerApiInfo()); return reply(id, false, 'queue_unavailable'); }
          post({ kind: 'tracks', playlistId: QUEUE_ID, items });
          return reply(id, true);
        }
        const api = gw();
        if (!api) return reply(id, false, 'gw_unavailable');
        try { post({ kind: 'tracks', playlistId: cmd.playlistId, items: await api.getTracks(cmd.playlistId) }); reply(id, true); }
        catch (e) { console.warn(TAG, 'getTracks', e); reply(id, false, String((e && e.message) || e)); }
        return undefined;
      }
      default: return reply(id, false, 'unknown_action');
    }
  }

  // Une commande à la fois (pas d'ordres contradictoires). Lecture / pause : seul le DERNIER ordre explicite compte — des clics
  // répétés pendant qu'une commande est encore en cours ne s'empilent plus (ils s'exécutaient les uns après les autres et
  // inversaient la lecture : « 3 s de lecture puis pause »).
  let queue = Promise.resolve();
  let waitingPP = []; // commandes lecture / pause / inverser pas encore démarrées
  // Volume : file à part et seul le DERNIER ordre compte. Avant, chaque cran (molette, raccourci, curseur) attendait la fin du
  // précédent (jusqu'à 3 s de vérification) derrière lecture / suivant : le volume « rattrapait » longtemps après, ou pas du tout.
  let volLane = Promise.resolve();
  let volWaiting = [];
  window.addEventListener('message', (ev) => {
    if (ev.source !== window || !ev.data || ev.data.channel !== CH_CMD || !ev.data.cmd) return;
    const cmd = ev.data.cmd;
    const job = { cmd, skipped: false };
    if (cmd.action === 'volume') {
      for (const w of volWaiting) { w.skipped = true; reply(w.cmd.id, true); } // remplacé par un ordre plus récent
      volWaiting = [job];
      volLane = volLane.then(() => {
        if (job.skipped) return undefined;
        volWaiting = volWaiting.filter((w) => w !== job);
        return run(cmd);
      }).catch((e) => { console.warn(TAG, 'volume échoué', e); reply(cmd.id, false, 'exception'); });
      return;
    }
    if (cmd.action === 'play' || cmd.action === 'pause' || cmd.action === 'toggle') {
      if (cmd.action !== 'toggle') {
        for (const w of waitingPP) { w.skipped = true; reply(w.cmd.id, true); } // remplacée par un ordre plus récent
        waitingPP = [];
      }
      waitingPP.push(job);
    }
    queue = queue.then(() => {
      if (job.skipped) return undefined;
      waitingPP = waitingPP.filter((w) => w !== job);
      return run(cmd);
    }).catch((e) => { console.warn(TAG, 'commande échouée', e); reply(cmd.id, false, 'exception'); });
  });

  // ── Diagnostic : à lancer dans la console de deezer.com ──────────────────
  window.__MO_DIAG__ = function () {
    const s = snapshot();
    const info = {
      etat: s,
      elementsMedia: mediaCandidates().map((m) => ({ tag: m.tagName, paused: m.paused, t: m.currentTime, d: m.duration, vol: m.volume })),
      positionState: posState,
      gestionnairesMediaSession: Object.keys(handlers),
      curseursBarreDuBas: sliders().map((x) => ({ tag: x.el.tagName, role: x.el.getAttribute('role'), label: x.label, now: x.now, min: x.min, max: x.max })),
      boutonsBarreDuBas: [...document.querySelectorAll('button[aria-label], [role="button"][aria-label]')].filter(inPlayerZone).map(lbl),
      lecteurDeezer: playerApiInfo(),
      valeursLecteurDeezer: { duree: dzCall('getDuration'), position: dzCall('getPosition'), volume: dzCall('getVolume'), enLecture: dzCall('isPlaying') },
      routeur: window.next ? 'Next.js' : (window.__remixContext ? 'Remix' : 'inconnu'),
      url: location.href,
      versionScriptPage: HOOK_VERSION,
    };
    console.log(TAG, 'diagnostic', info);
    return info;
  };

  console.debug(TAG, 'hook installé', HOOK_VERSION);
})();
