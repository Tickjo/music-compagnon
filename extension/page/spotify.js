// page/spotify.js — monde MAIN (page open.spotify.com), chargé à document_start
//
// Équivalent de hook.js pour Spotify Web : lit ce que le lecteur web expose et envoie le MÊME format d'état au bridge
// (provider: 'spotify'), donc l'application, l'overlay, Discord, la barre des tâches et le mod fonctionnent sans changement.
//
// RIEN n'est inventé : pas d'API Spotify (OAuth / Web API), pas de jeton Spotify. Seules sources utilisées :
//   • Media Session du navigateur (titre, artiste, album, pochette, état lecture/pause, gestionnaires play/pause/suivant…) ;
//   • le DOM du lecteur web (data-testid du lecteur : titre, artiste, pochette, temps, boutons, curseurs) ;
//   • l'élément média de la page (dernier recours).
// Chaque donnée a plusieurs sources ; celles utilisées sont indiquées dans `diag`. Les identifiants data-testid de Spotify
// peuvent changer : en cas de souci, ouvre la console (F12) sur open.spotify.com et lance `__MO_DIAG__()`.
//
// Playlists : non gérées avec Spotify (uniquement Deezer) ; ces commandes répondent « unsupported_platform ».

(function () {
  'use strict';
  if (window.__MO_HOOKED__) return;
  window.__MO_HOOKED__ = true;

  const HOOK_VERSION = '1.14.4'; // aligné sur le manifest (la popup compare)
  const TAG = '[MusicOverlay/Spotify]';
  const CH_PAGE = '__MO_PAGE__';
  const CH_CMD = '__MO_CMD__';
  const STATE_EVERY_MS = 1000;

  const handlers = Object.create(null);
  const medias = new Set();
  let lastPlayed = null;
  let posState = null;

  // ── 1. Captures (mêmes que hook.js) ──────────────────────────────────────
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
  const reply = (id, ok, error) => post({ kind: 'result', id, ok, error: error || null });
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
  const tid = (id, root) => { try { return (root || document).querySelector(`[data-testid="${id}"]`); } catch (e) { return null; } };
  const text = (el) => ((el && (el.textContent || el.innerText)) || '').trim();
  const lbl = (el) => ((el && ((el.getAttribute('aria-label') || el.getAttribute('title')) || '')) + '').trim().toLowerCase();

  const TIME_RE = /^-?\d{1,2}:\d{2}(:\d{2})?$/;
  function parseTime(s) {
    s = String(s || '').trim();
    if (!TIME_RE.test(s)) return null;
    const neg = s.startsWith('-');
    const sec = s.replace('-', '').split(':').map(Number).reduce((a, p) => a * 60 + p, 0);
    return neg ? -sec : sec;
  }

  function pickMedia() {
    const all = new Set(medias);
    try { document.querySelectorAll('audio, video').forEach((e) => all.add(e)); } catch (e) { /* ignore */ }
    const els = [...all].filter((el) => isFinite(el.duration) && el.duration > 0);
    return els.find((el) => !el.paused && !el.ended) || (lastPlayed && els.includes(lastPlayed) ? lastPlayed : null) || els[0] || null;
  }

  function sliderIn(el) {
    if (!el) return null;
    const input = el.tagName === 'INPUT' ? el : (el.querySelector && el.querySelector('input[type="range"], [role="slider"]'));
    const node = input || el;
    const num = (a, b) => parseFloat(node.getAttribute(a) ?? b);
    const min = num('aria-valuemin', node.min ?? 0) || 0;
    const max = num('aria-valuemax', node.max);
    const now = num('aria-valuenow', node.value);
    if (!isFinite(max) || !isFinite(now) || max <= min) return null;
    return { el: node, min, max, now };
  }
  const progressSlider = () => sliderIn(tid('playback-progressbar'));
  const volumeSlider = () => sliderIn(tid('volume-bar'));

  function bestArtwork(md) {
    if (!md || !md.artwork || !md.artwork.length) return null;
    const best = [...md.artwork].sort((a, b) => (parseInt((b.sizes || '0').split('x')[0], 10) || 0) - (parseInt((a.sizes || '0').split('x')[0], 10) || 0))[0];
    return best && best.src ? String(best.src) : null;
  }

  // ── 2. Lecture des données du lecteur ────────────────────────────────────
  // Libellés du bouton lecture/pause de Spotify (localisés) : « Pause » affiché → ça joue ; « Lecture » → en pause.
  const PAUSE_RE = /^(pause|pauser|mettre en pause|pausar|pausa|pauzeren|pausieren|приостановить|一時停止)/;
  const PLAY_RE = /^(play|lecture|lire|reproducir|reproduzir|riproduci|wiedergabe|afspelen|воспроизвести|再生)/;
  function playButtonState() {
    const b = tid('control-button-playpause');
    if (!b) return null;
    const l = lbl(b);
    if (PAUSE_RE.test(l)) return { playing: true, label: l, el: b };
    if (PLAY_RE.test(l)) return { playing: false, label: l, el: b };
    return { playing: null, label: l, el: b };
  }

  // Le temps affiché par Spotify est en secondes ENTIÈRES (« 0:12 ») : lu tel quel, il retarde de 0 à 1 s sur Deezer (qui donne
  // des secondes fractionnaires). On affine : dès que l'affichage change de seconde, on sait que la position vient de passer
  // pile sur cette seconde, et on avance à partir de là.
  let domClock = { shown: null, at: 0, key: null };
  function refineDom(cur, key, playing) {
    const now = Date.now();
    if (domClock.key !== key || domClock.shown === null || cur < domClock.shown || cur - domClock.shown > 3) {
      domClock = { shown: cur, at: now, key, exact: false };
    } else if (cur !== domClock.shown) {
      domClock = { shown: cur, at: now, key, exact: true };
    }
    if (!playing) return cur;
    // Avant la première transition on ne connaît que la partie entière : on suppose la milieu de la seconde (erreur ≤ 0,5 s).
    const base = domClock.exact ? cur : cur + 0.5;
    return Math.min(cur + 1, base + (now - domClock.at) / 1000);
  }

  function readTimes(media, key, playingGuess) {
    const cur = parseTime(text(tid('playback-position')));
    const tot = parseTime(text(tid('playback-duration')));
    let domTotal = null;
    if (cur !== null && tot !== null) domTotal = tot < 0 ? Math.abs(cur) + Math.abs(tot) : tot;
    // 1. Élément média de la page, s'il correspond au titre affiché : précision à la milliseconde.
    if (media && isFinite(media.currentTime) && (domTotal === null || Math.abs(media.duration - domTotal) < 2)) {
      return { current: media.currentTime, total: media.duration, src: 'media' };
    }
    if (domTotal > 0) {
      const c = Math.min(Math.abs(cur), domTotal);
      return { current: Math.min(domTotal, refineDom(c, key, playingGuess)), total: domTotal, src: 'dom' };
    }
    if (posState && posState.duration > 0 && Date.now() - posState.ts < 600000) return { current: Math.min(posState.duration, posState.position), total: posState.duration, src: 'session' };
    const sl = progressSlider();
    if (sl && sl.max - sl.min > 30) { const scale = sl.max > 20000 ? 1000 : 1; return { current: (sl.now - sl.min) / scale, total: (sl.max - sl.min) / scale, src: 'slider' }; }
    if (media) return { current: media.currentTime, total: media.duration, src: 'media' };
    return { current: 0, total: 0, src: 'none' };
  }

  function readDomTrack() {
    const w = tid('now-playing-widget');
    const title = text(tid('context-item-link', w || undefined)) || null;
    let artist = null;
    const a = tid('context-item-info-artist', w || undefined);
    if (a) artist = text(a) || null;
    let cover = null;
    const img = (w && (tid('cover-art-image', w) || w.querySelector('img'))) || null;
    if (img && img.src) cover = String(img.src);
    let url = null;
    const l = tid('context-item-link', w || undefined);
    const href = l && l.getAttribute && l.getAttribute('href');
    if (href && /^\/(track|episode)\/[\w]+/.test(href)) url = 'https://open.spotify.com' + href.split('?')[0];
    return { title, artist, cover, url };
  }

  let sample = { key: null, time: -1, movedTs: 0 };
  let staleSince = 0;

  // Bouton aléatoire du lecteur : « false » éteint, « true » ou « mixed » (aléatoire intelligent) allumé.
  function shuffleState() {
    const b = tid('control-button-shuffle');
    const v = b && b.getAttribute('aria-checked');
    return v === 'false' ? false : v === 'true' || v === 'mixed' ? true : null;
  }

  async function cmdShuffle(id, want) {
    const b = tid('control-button-shuffle');
    if (!b) return reply(id, false, 'cannot_shuffle');
    const target = typeof want === 'boolean' ? want : !shuffleState();
    // le bouton passe par éteint, allumé, puis parfois « intelligent » : deux clics au plus pour revenir à éteint
    for (let i = 0; i < 2 && shuffleState() !== target; i++) {
      const before = b.getAttribute('aria-checked');
      clickEl(b);
      if (before === null) break;
      if (!(await waitFor(() => b.getAttribute('aria-checked') !== before, 1500, 100))) break;
    }
    soon(100);
    return shuffleState() === null || shuffleState() === target ? reply(id, true) : reply(id, false, 'state_unchanged');
  }

  function snapshot() {
    let md = null, playbackState = 'none';
    try { const ms = navigator.mediaSession; if (ms) { md = ms.metadata; playbackState = ms.playbackState || 'none'; } } catch (e) { /* ignore */ }
    const dom = readDomTrack();
    const title = (md && md.title) || dom.title || null;
    const artist = (md && md.artist) || dom.artist || null;
    const album = md && md.album ? md.album : null;
    const cover = bestArtwork(md) || dom.cover;

    const media = pickMedia();
    const key = (title || '') + '\u0000' + (artist || '');
    const btn0 = playButtonState();
    const guess = playbackState === 'playing' || playbackState === 'paused' ? playbackState === 'playing' : btn0 && btn0.playing !== null ? btn0.playing : !!(media && !media.paused);
    const times = readTimes(media, key, guess);
    const now = Date.now();
    if (sample.key !== key) sample = { key, time: times.current, movedTs: now };
    else if (Math.abs(times.current - sample.time) >= (times.src === 'media' ? 0.05 : 0.5)) { sample.time = times.current; sample.movedTs = now; }
    const advancing = times.total > 0 && now - sample.movedTs < (times.src === 'media' ? 900 : 1800);

    const btn = playButtonState();
    const liveMedia = !!(media && !media.paused && !media.ended);
    if (playbackState === 'paused' && liveMedia) { if (!staleSince) staleSince = now; } else staleSince = 0;
    const sessionStale = staleSince > 0 && now - staleSince > 1200;
    let playing, playSrc;
    if (!sessionStale && (playbackState === 'playing' || playbackState === 'paused')) { playing = playbackState === 'playing'; playSrc = 'session'; }
    else if (btn && btn.playing !== null) { playing = btn.playing; playSrc = 'button'; }
    else if (media) { playing = !media.paused && !media.ended; playSrc = 'media'; }
    else if (advancing) { playing = true; playSrc = 'time'; }
    else { playing = false; playSrc = 'none'; }

    const vs = volumeSlider();
    let volume = null, canVolume = false, volSrc = 'none';
    if (vs) { volume = Math.max(0, Math.min(1, (vs.now - vs.min) / (vs.max - vs.min))); canVolume = true; volSrc = 'slider'; }
    else if (media) { volume = media.volume; canVolume = true; volSrc = 'media'; }

    const seekSrc = handlers.seekto ? 'session' : progressSlider() ? 'slider' : media ? 'media' : 'non';
    return {
      provider: 'spotify',
      title, artist, album, cover,
      url: title ? dom.url || null : null,
      playing: !!title && playing,
      position: times.current,
      duration: times.total,
      volume, canVolume,
      shuffle: shuffleState(),
      canSeek: times.total > 0 && seekSrc !== 'non',
      diag: `temps=${times.src} lecture=${playSrc}(${playbackState}/${btn ? btn.label : '-'}) volume=${volSrc} seek=${seekSrc}`,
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
  setInterval(() => {
    if (Date.now() - lastSent.at >= STATE_EVERY_MS) return sendState();
    const st = snapshot();
    if (st.playing !== lastSent.playing || (st.title || '') + '\u0000' + (st.artist || '') !== lastSent.key) sendState();
    return undefined;
  }, 300);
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

  const ptrEvent = (t, base, buttons) => (typeof PointerEvent === 'function'
    ? new PointerEvent(t, Object.assign({ pointerId: 1, pointerType: 'mouse', isPrimary: true, buttons }, base))
    : new MouseEvent(t, Object.assign({ buttons }, base)));

  /** Place un curseur à la fraction donnée en simulant un vrai appui + glissé + relâchement (pointeur ET souris) sur la zone
   *  VISIBLE du curseur. Spotify réagit à ces événements sur son conteneur, pas toujours à l'<input> natif. */
  function dragSliderFraction(el, frac) {
    frac = Math.max(0, Math.min(1, frac));
    const r = el.getBoundingClientRect();
    const x = r.left + r.width * frac, y = r.top + r.height / 2;
    const target = document.elementFromPoint(x, y) || el;
    const base = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, view: window };
    const mouse = (t, buttons) => new MouseEvent(t, Object.assign({ buttons }, base));
    target.dispatchEvent(ptrEvent('pointerdown', base, 1)); target.dispatchEvent(mouse('mousedown', 1));
    target.dispatchEvent(ptrEvent('pointermove', base, 1)); target.dispatchEvent(mouse('mousemove', 1));
    target.dispatchEvent(ptrEvent('pointerup', base, 0)); target.dispatchEvent(mouse('mouseup', 0)); target.dispatchEvent(mouse('click', 0));
  }

  /** Valeur native de l'<input range> (compatible React : setter natif + événements input / change). */
  function setInputFraction(s, frac) {
    const el = s.el;
    if (!el || el.tagName !== 'INPUT') return false;
    frac = Math.max(0, Math.min(1, frac));
    const v = String(s.min + (s.max - s.min) * frac);
    const d = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
    if (d && d.set) d.set.call(el, v); else el.value = v;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return true;
  }

  /** Curseur de progression : même méthode qu'avant (valeur native, sinon clic simulé). */
  function setSliderFraction(s, frac) {
    if (!setInputFraction(s, frac)) dragSliderFraction(s.el, frac);
  }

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
      () => { const b = playButtonState(); if (b && (pickMedia() || b.playing !== target)) { clickEl(b.el); return true; } return false; },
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
      const b = tid(next ? 'control-button-skip-forward' : 'control-button-skip-back');
      if (b) { clickEl(b); did = true; }
    }
    if (!did) return reply(id, false, next ? 'no_next_control' : 'no_prev_control');
    // « Précédent » de Spotify revient au début du titre s'il a déjà démarré : un retour de position compte aussi.
    const changed = await waitFor(() => { const s = snapshot(); return s.title !== before.title || s.artist !== before.artist || s.position < before.position - 2; }, 3500, 200);
    soon(50);
    return changed ? reply(id, true) : reply(id, false, 'state_unchanged');
  }

  async function cmdSeek(id, seconds) {
    const s0 = snapshot();
    if (!(s0.duration > 0)) return reply(id, false, 'cannot_seek');
    const target = Math.max(0, Math.min(s0.duration - 1, seconds));
    const sl = progressSlider();
    const media = pickMedia();
    if (handlers.seekto) handlers.seekto({ action: 'seekto', seekTime: target });
    else if (sl) setSliderFraction(sl, target / s0.duration);
    else if (media) media.currentTime = target;
    else return reply(id, false, 'cannot_seek');
    const ok = await waitFor(() => Math.abs(snapshot().position - target) < 4, 2500, 200);
    soon(50);
    return ok ? reply(id, true) : reply(id, false, 'seek_not_applied');
  }

  async function cmdVolume(id, value) {
    value = Math.max(0, Math.min(1, Number(value)));
    const media = pickMedia();
    const applied = () => { const s = snapshot(); return s.canVolume && s.volume !== null && Math.abs(s.volume - value) < 0.08; };
    // Plusieurs méthodes, de la plus fidèle à l'interface de Spotify à la plus brute ; on passe à la suivante seulement si le
    // curseur de la page n'a PAS bougé (jamais de double réglage).
    const attempts = [
      () => { const vs = volumeSlider(); return !!vs && setInputFraction(vs, value); },
      () => { const bar = tid('volume-bar'); if (!bar) return false; dragSliderFraction(bar, value); return true; },
      () => { const vs = volumeSlider(); if (!vs || vs.el === tid('volume-bar')) return false; dragSliderFraction(vs.el, value); return true; },
      () => { if (!media) return false; media.volume = value; return true; },
    ];
    for (const t of attempts) {
      if (applied()) { soon(50); return reply(id, true); }
      let did = false;
      try { did = t(); } catch (e) { /* méthode suivante */ }
      if (!did) continue;
      if (await waitFor(() => applied() || (media && Math.abs(media.volume - value) < 0.02 && !volumeSlider()), 900, 100)) { soon(50); return reply(id, true); }
    }
    if (applied()) { soon(50); return reply(id, true); }
    return reply(id, false, volumeSlider() || media ? 'volume_not_applied' : 'cannot_set_volume');
  }

  async function run(cmd) {
    const id = cmd.id;
    switch (cmd.action) {
      case 'play': return cmdPlayPause(id, true);
      case 'pause': return cmdPlayPause(id, false);
      case 'toggle': return cmdPlayPause(id, null);
      case 'next': return cmdSkip(id, true);
      case 'prev': return cmdSkip(id, false);
      case 'seek': return cmdSeek(id, cmd.seconds);
      case 'volume': return cmdVolume(id, cmd.value);
      case 'shuffle': return cmdShuffle(id, cmd.on);
      // Playlists : uniquement avec Deezer.
      case 'getPlaylists': case 'getTracks': case 'playTrack': case 'playPlaylist': return reply(id, false, 'unsupported_platform');
      default: return reply(id, false, 'unknown_action');
    }
  }

  // Une commande à la fois (pas d'ordres contradictoires). Lecture / pause : seul le DERNIER ordre explicite compte — des clics
  // répétés pendant qu'une commande est encore en cours ne s'empilent plus (ils s'exécutaient les uns après les autres et
  // inversaient la lecture : « 3 s de lecture puis pause »).
  let queue = Promise.resolve();
  let waitingPP = []; // commandes lecture / pause / inverser pas encore démarrées
  window.addEventListener('message', (ev) => {
    if (ev.source !== window || !ev.data || ev.data.channel !== CH_CMD || !ev.data.cmd) return;
    const cmd = ev.data.cmd;
    const job = { cmd, skipped: false };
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

  // ── Diagnostic : à lancer dans la console de open.spotify.com ────────────
  window.__MO_DIAG__ = function () {
    const info = {
      etat: snapshot(),
      elementsMedia: [...medias].map((m) => ({ tag: m.tagName, paused: m.paused, t: m.currentTime, d: m.duration, vol: m.volume })),
      positionState: posState,
      gestionnairesMediaSession: Object.keys(handlers),
      domLecteur: {
        widget: !!tid('now-playing-widget'), titre: text(tid('context-item-link')), artiste: text(tid('context-item-info-artist')),
        temps: [text(tid('playback-position')), text(tid('playback-duration'))],
        boutons: ['control-button-playpause', 'control-button-skip-forward', 'control-button-skip-back'].map((i) => [i, !!tid(i), lbl(tid(i))]),
        barreProgression: !!progressSlider(), barreVolume: !!volumeSlider(),
      },
      url: location.href,
      versionScriptPage: HOOK_VERSION,
    };
    console.log(TAG, 'diagnostic', info);
    return info;
  };

  console.debug(TAG, 'script installé', HOOK_VERSION);
})();
