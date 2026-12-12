// page/video.js — monde MAIN. Moteur commun aux lecteurs vidéo (YouTube, Twitch) ; chargé AVANT page/youtube.js / page/twitch.js,
// qui lui passent leur configuration. Envoie le MÊME format d'état que hook.js / spotify.js (champ `provider`), donc l'application,
// l'overlay, Discord, la barre des tâches, le Stream Deck et le mod fonctionnent sans changement.
//
// Aucune API inventée : uniquement l'élément <video> de la page (play/pause/currentTime/duration/volume — API standard du navigateur),
// la Media Session du navigateur (métadonnées) et ce que chaque site expose dans sa page (voir youtube.js / twitch.js).
// Chaque commande est VÉRIFIÉE par l'état réel : en cas d'échec la réponse est une erreur explicite, jamais un faux succès.

(function () {
  'use strict';
  window.__MO_VIDEO__ = function (cfg) {
    if (window.__MO_HOOKED__) return;
    window.__MO_HOOKED__ = true;

    const HOOK_VERSION = '1.14.0'; // aligné sur le manifest (la popup compare)
    const TAG = `[MusicOverlay/${cfg.label}]`;
    const CH_PAGE = '__MO_PAGE__';
    const CH_CMD = '__MO_CMD__';
    const STATE_EVERY_MS = 1000;

    const medias = new Set();
    let lastPlayed = null;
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
    const settle = (p) => { try { if (p && typeof p.catch === 'function') p.catch(() => {}); } catch (e) { /* ignore */ } };
    const safe = (fn, dflt) => { try { const v = fn(); return v === undefined ? dflt : v; } catch (e) { return dflt; } };

    function bestArtwork(md) {
      if (!md || !md.artwork || !md.artwork.length) return null;
      const best = [...md.artwork].sort((a, b) => (parseInt((b.sizes || '0').split('x')[0], 10) || 0) - (parseInt((a.sizes || '0').split('x')[0], 10) || 0))[0];
      return best && best.src ? String(best.src) : null;
    }

    /** Élément <video> du lecteur : celui désigné par le site, sinon celui qui joue, sinon le dernier lancé. */
    function pickMedia() {
      const site = safe(() => cfg.video && cfg.video(), null);
      if (site) return site;
      const all = new Set(medias);
      try { document.querySelectorAll('video').forEach((e) => all.add(e)); } catch (e) { /* ignore */ }
      const els = [...all].filter((el) => el.readyState === undefined || el.readyState > 0 || (isFinite(el.duration) && el.duration > 0));
      return els.find((el) => !el.paused && !el.ended) || (lastPlayed && els.includes(lastPlayed) ? lastPlayed : null) || els[0] || null;
    }

    let lastTrack = null; // dernier titre « réel » (pendant une publicité, on garde le titre précédent)
    let lastNo = 0;

    function snapshot() {
      let md = null, playbackState = 'none';
      try { const ms = navigator.mediaSession; if (ms) { md = ms.metadata; playbackState = ms.playbackState || 'none'; } } catch (e) { /* ignore */ }
      const media = pickMedia();
      const t = safe(() => cfg.track(md, media), null) || {};
      let track = t.title ? { title: t.title, artist: t.artist || null, album: t.album || null, cover: t.cover || bestArtwork(md) || null, url: t.url || null } : null;
      const ad = !!t.ad;
      if (ad && lastTrack) track = lastTrack; // publicité : on n'affiche pas son titre, on garde celui du contenu
      else if (track && !ad) lastTrack = track;
      else if (!track) lastTrack = null;

      let playing = false, playSrc = 'none';
      if (media) { playing = !media.paused && !media.ended; playSrc = 'media'; }
      else if (playbackState === 'playing') { playing = true; playSrc = 'session'; }

      const dur = media && isFinite(media.duration) && media.duration > 0 && !t.live && !ad ? media.duration : 0;
      const pos = dur > 0 ? Math.min(dur, media.currentTime || 0) : 0;
      // Vitesse de lecture (YouTube x2…) : sans elle, la barre Discord et les paroles dérivent.
      const rate = media && isFinite(media.playbackRate) && media.playbackRate > 0 ? Math.min(16, media.playbackRate) : 1;
      let volume = null, canVolume = false;
      if (media && isFinite(media.volume)) { volume = media.muted ? 0 : media.volume; canVolume = true; }

      return {
        provider: cfg.provider,
        title: track ? track.title : null,
        artist: track ? track.artist : null,
        album: track ? track.album : null,
        cover: track ? track.cover : null,
        url: track ? track.url || null : null,
        playing: !!track && playing,
        position: pos,
        duration: dur,
        rate,
        volume, canVolume,
        canSeek: dur > 0,
        live: !!t.live,
        ad,
        diag: `lecture=${playSrc}(${playbackState}) pub=${ad ? 'oui' : 'non'} direct=${t.live ? 'oui' : 'non'}`,
        hook: HOOK_VERSION,
        ts: Date.now(),
      };
    }

    let lastSent = { playing: null, key: null, at: 0 };
    const keyOf = (st) => (st.title || '') + '\u0000' + (st.artist || '');
    function sendState() {
      const st = snapshot();
      lastSent = { playing: st.playing, key: keyOf(st), at: Date.now() };
      post({ kind: 'state', state: st });
    }
    setInterval(() => {
      if (Date.now() - lastSent.at >= STATE_EVERY_MS) return sendState();
      const st = snapshot();
      if (st.playing !== lastSent.playing || keyOf(st) !== lastSent.key) sendState();
      return undefined;
    }, 300);
    try {
      ['play', 'playing', 'pause', 'ended', 'seeked', 'emptied', 'loadedmetadata', 'volumechange'].forEach((t) =>
        document.addEventListener(t, () => setTimeout(sendState, 30), true));
    } catch (e) { /* ignore */ }
    const soon = (ms) => setTimeout(sendState, ms || 250);

    // ── Commandes ───────────────────────────────────────────────────────────
    async function cmdPlayPause(id, want /* true = play, false = pause, null = inverser */) {
      const before = snapshot();
      if (!before.title) return reply(id, false, cfg.noPlayerError);
      const target = want === null ? !before.playing : want;
      if (before.playing === target) return reply(id, true);
      const media = pickMedia();
      const tries = [
        () => (cfg.control && cfg.control.toggle ? cfg.control.toggle(target) : false),
        () => { if (!media) return false; if (target) settle(media.play()); else media.pause(); return true; },
      ];
      let attempted = false;
      for (const t of tries) {
        let did = false;
        try { did = !!t(); } catch (e) { /* ignore */ }
        if (!did) continue;
        attempted = true;
        if (await waitFor(() => snapshot().playing === target, 2500, 200)) { soon(50); return reply(id, true); }
      }
      return reply(id, false, attempted ? 'state_unchanged' : 'no_player');
    }

    async function cmdSkip(id, next) {
      const before = snapshot();
      const fn = cfg.control && (next ? cfg.control.next : cfg.control.prev);
      if (!fn) return reply(id, false, next ? 'no_next_control' : 'no_prev_control');
      let did = false;
      try { did = !!fn(before); } catch (e) { /* ignore */ }
      if (!did) return reply(id, false, next ? 'no_next_control' : 'no_prev_control');
      const changed = await waitFor(() => { const s = snapshot(); return s.title !== before.title || s.artist !== before.artist || (!next && s.position < before.position - 2); }, 4000, 200);
      soon(50);
      return changed ? reply(id, true) : reply(id, false, 'state_unchanged');
    }

    async function cmdSeek(id, seconds) {
      const s0 = snapshot();
      const media = pickMedia();
      if (!media || !(s0.duration > 0)) return reply(id, false, 'cannot_seek');
      const target = Math.max(0, Math.min(s0.duration - 1, seconds));
      media.currentTime = target;
      const ok = await waitFor(() => Math.abs(snapshot().position - target) < 3, 2500, 200);
      soon(50);
      return ok ? reply(id, true) : reply(id, false, 'seek_not_applied');
    }

    async function cmdVolume(id, value) {
      const media = pickMedia();
      if (!media) return reply(id, false, 'cannot_set_volume');
      const v = Math.max(0, Math.min(1, value));
      try { if (cfg.control && cfg.control.setVolume) cfg.control.setVolume(v); } catch (e) { /* ignore */ }
      if (Math.abs((media.muted ? 0 : media.volume) - v) > 0.02) { media.volume = v; if (v > 0) media.muted = false; }
      const ok = await waitFor(() => { const s = snapshot(); return s.canVolume && s.volume !== null && Math.abs(s.volume - v) < 0.08; }, 2000, 200);
      soon(50);
      return ok ? reply(id, true) : reply(id, false, 'volume_not_applied');
    }

    // Lancer une vidéo précise (écoute en groupe) : seulement si la page sait le faire (YouTube) et que l'identifiant est bien formé.
    async function cmdOpenTrack(id, trackId, seconds) {
      if (!cfg.open) return reply(id, false, 'unsupported_platform');
      if (typeof trackId !== 'string' || !/^[\w-]{11}$/.test(trackId)) return reply(id, false, 'bad_track_id');
      const start = Math.max(0, Math.min(86400, Number(seconds) || 0));
      let did = false;
      try { did = !!cfg.open(trackId, start); } catch (e) { /* ignore */ }
      if (!did) return reply(id, false, 'no_player');
      const ok = await waitFor(() => String(snapshot().url || '').includes(trackId), 8000, 250);
      soon(50);
      return ok ? reply(id, true) : reply(id, false, 'state_unchanged');
    }

    async function run(cmd) {
      const id = cmd.id;
      switch (cmd.action) {
        case 'openTrack': return cmdOpenTrack(id, cmd.trackId, cmd.seconds);
        case 'play': return cmdPlayPause(id, true);
        case 'pause': return cmdPlayPause(id, false);
        case 'toggle': return cmdPlayPause(id, null);
        case 'next': return cmdSkip(id, true);
        case 'prev': return cmdSkip(id, false);
        case 'seek': return cmdSeek(id, cmd.seconds);
        case 'volume': return cmdVolume(id, cmd.value);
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

    // Diagnostic : à lancer dans la console (F12) de la page.
    window.__MO_DIAG__ = function () {
      const info = {
        etat: snapshot(),
        elementsVideo: [...medias].map((m) => ({ paused: m.paused, t: m.currentTime, d: m.duration, vol: m.volume, muted: m.muted })),
        site: safe(() => cfg.diag && cfg.diag(), null),
        url: location.href,
        versionScriptPage: HOOK_VERSION,
      };
      console.log(TAG, 'diagnostic', info);
      return info;
    };

    console.debug(TAG, 'script installé', HOOK_VERSION);
  };
})();
