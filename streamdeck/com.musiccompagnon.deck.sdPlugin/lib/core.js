'use strict';
// Logique du plugin Stream Deck « Music Compagnon » (sans dépendance au Stream Deck : testable seule).
//  - lit port + jeton dans bridge.json (même dossier que l'application, jamais copiés ailleurs, jamais journalisés) ;
//  - se connecte à ws://127.0.0.1:<port> avec le rôle « streamdeck » et se reconnecte tout seul ;
//  - mémorise l'état musical reçu et envoie les commandes simples (lecture/pause, suivant, précédent, volume).

const fs = require('fs');
const os = require('os');
const path = require('path');
const WebSocket = require('ws');

// Version du plugin : annoncée à l'application, qui prévient si une version plus récente est livrée (= manifest.json sans le dernier « .0 »).
const PLUGIN_VERSION = '1.1.0';
const VOLUME_STEP = 0.1; // pas par défaut (réglable par touche : 1 à 50 %)

// Interrupteurs de « Fonctionnalités » pilotables (mêmes identifiants que l'application) et libellé court de la touche.
const FEATURES = {
  overlay: 'Overlay', discord: 'Discord', minecraft: 'Minecraft', taskbar: 'Barre des tâches', stream: 'Stream OBS',
};

// Plateformes (une seule touche « Plateforme », au choix dans ses options).
const PLATFORMS = { deezer: 'Deezer', spotify: 'Spotify web', spotify_app: 'Spotify appli', youtube: 'YouTube', twitch: 'Twitch' };

// Options à interrupteur de l'overlay (une seule touche « Option de l'overlay », au choix dans ses options).
const OVERLAY_OPTIONS = {
  animations: 'Animations', only_when_playing: 'Seulement en lecture', show_cover: 'Pochette', show_title: 'Titre',
  show_artist: 'Artiste', show_album: 'Album', show_progress: 'Progression', show_buttons: 'Boutons',
  show_service: 'Service', show_lyrics: 'Paroles', clickable: 'Cliquable', drag_anywhere: 'Clic gauche : déplacer',
};

/** Pas en pourcentage (1 à 50) → fraction ; valeur invalide : `fallback`. */
function stepOf(settings, fallback = VOLUME_STEP) {
  const n = Number(settings && settings.step);
  if (!Number.isFinite(n) || n < 1 || n > 50) return fallback;
  return Math.round(n) / 100;
}
const RESULT_TIMEOUT_MS = 6000;

function configDir(env = process.env) {
  if (env.MUSIC_OVERLAY_HOME) return env.MUSIC_OVERLAY_HOME;
  return path.join(os.homedir(), '.music-overlay');
}

/** Lit bridge.json ; renvoie { port, token } ou null (application jamais lancée / fichier illisible). */
function readBridgeConfig(dir = configDir()) {
  try {
    const j = JSON.parse(fs.readFileSync(path.join(dir, 'bridge.json'), 'utf8'));
    const port = Number(j.port);
    if (!Number.isInteger(port) || port < 1024 || port > 65535) return null;
    if (typeof j.token !== 'string' || j.token.length < 16) return null;
    return { port, token: j.token };
  } catch (_) {
    return null;
  }
}

function clamp01(v) { return Math.max(0, Math.min(1, v)); }

/** Nouveau volume (0..1) après un pas, arrondi à 1 % ; null si le volume est inconnu. */
function stepVolume(current, delta) {
  if (typeof current !== 'number' || !isFinite(current)) return null;
  return Math.round(clamp01(current + delta) * 100) / 100;
}

class Bridge {
  /** opts: { dir, onChange(), reconnectMs, log(msg) } */
  constructor(opts = {}) {
    this.dir = opts.dir || configDir();
    this.onChange = opts.onChange || (() => {});
    this.log = opts.log || (() => {});
    this.reconnectMs = opts.reconnectMs || 2000;
    this.ws = null;
    this.connected = false; // connecté ET authentifié (le serveur a répondu après notre « hello »)
    this.extension = false; // l'extension Brave est-elle connectée à l'application ?
    this.platform = 'deezer';
    this.state = null;
    this.features = {};
    this.pending = new Map();
    this.seq = 0;
    this.timer = null;
    this.stopped = false;
    this.noConfig = false;
  }

  start() { this.stopped = false; this._connect(); }

  stop() {
    this.stopped = true;
    clearTimeout(this.timer);
    if (this.ws) { try { this.ws.close(); } catch (_) { /* ignore */ } }
    this._reset();
  }

  _reset() {
    const was = this.connected;
    this.connected = false; this.extension = false; this.state = null; this.features = {}; this.ws = null;
    for (const [, p] of this.pending) { clearTimeout(p.timer); p.resolve({ ok: false, error: 'disconnected' }); }
    this.pending.clear();
    if (was) this.onChange();
  }

  _retry() {
    if (this.stopped) return;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this._connect(), this.reconnectMs);
  }

  _connect() {
    if (this.stopped) return;
    const cfg = readBridgeConfig(this.dir);
    this.noConfig = !cfg;
    if (!cfg) { this.onChange(); return this._retry(); }
    let ws;
    try {
      ws = new WebSocket(`ws://127.0.0.1:${cfg.port}`, { handshakeTimeout: 4000 });
    } catch (_) { return this._retry(); }
    this.ws = ws;
    ws.on('open', () => ws.send(JSON.stringify({ type: 'hello', role: 'streamdeck', token: cfg.token, version: PLUGIN_VERSION })));
    ws.on('message', (data) => {
      let m; try { m = JSON.parse(String(data)); } catch (_) { return; }
      this._onMessage(m);
    });
    ws.on('error', () => { /* 'close' suit toujours */ });
    ws.on('close', () => {
      if (this.ws === ws) { this._reset(); this._retry(); }
    });
  }

  _onMessage(m) {
    if (!m || typeof m !== 'object') return;
    switch (m.type) {
      case 'status':
        this.connected = true; this.extension = !!m.extension; break;
      case 'platform':
        this.connected = true; this.platform = m.platform === 'spotify' ? 'spotify' : 'deezer'; break;
      case 'state':
        this.connected = true;
        this.state = m.state && typeof m.state === 'object' ? m.state : null; break;
      case 'features':
        this.connected = true;
        this.features = m.features && typeof m.features === 'object' ? m.features : {}; break;
      case 'result': {
        const p = this.pending.get(m.id);
        if (p) { clearTimeout(p.timer); this.pending.delete(m.id); p.resolve({ ok: !!m.ok, error: m.error || null }); }
        return;
      }
      default: return;
    }
    this.onChange();
  }

  /** Envoie une commande ; résout { ok, error } (jamais de rejet). */
  command(action, params = {}) {
    return new Promise((resolve) => {
      if (!this.connected || !this.ws || this.ws.readyState !== WebSocket.OPEN) return resolve({ ok: false, error: 'bridge_offline' });
      if (!this.extension) return resolve({ ok: false, error: 'extension_offline' });
      const id = `k${++this.seq}`;
      const timer = setTimeout(() => { this.pending.delete(id); resolve({ ok: false, error: 'timeout' }); }, RESULT_TIMEOUT_MS);
      this.pending.set(id, { resolve, timer });
      try { this.ws.send(JSON.stringify({ type: 'cmd', id, action, ...params })); }
      catch (_) { clearTimeout(timer); this.pending.delete(id); resolve({ ok: false, error: 'send_failed' }); }
    });
  }

  /** Message d'interrupteur / réglage (fonctionne même sans extension Brave) ; résout { ok, error }. */
  _request(msg) {
    return new Promise((resolve) => {
      if (!this.connected || !this.ws || this.ws.readyState !== WebSocket.OPEN) return resolve({ ok: false, error: 'bridge_offline' });
      const rid = `f${++this.seq}`;
      const timer = setTimeout(() => { this.pending.delete(rid); resolve({ ok: false, error: 'timeout' }); }, RESULT_TIMEOUT_MS);
      this.pending.set(rid, { resolve, timer });
      try { this.ws.send(JSON.stringify({ ...msg, id: rid })); }
      catch (_) { clearTimeout(timer); this.pending.delete(rid); resolve({ ok: false, error: 'send_failed' }); }
    });
  }

  /** Inverse un interrupteur de « Fonctionnalités ». */
  setFeature(id) {
    if (!Object.prototype.hasOwnProperty.call(FEATURES, id)) return Promise.resolve({ ok: false, error: 'unknown_feature' });
    return this._request({ type: 'set', feature: id });
  }

  /** Réglage riche : { op: 'platform' | 'option' | 'adjust' | 'style' | 'ui', … }. */
  deck(msg) { return this._request({ type: 'deck', ...msg }); }

  togglePlatform(p) {
    if (!Object.prototype.hasOwnProperty.call(PLATFORMS, p)) return Promise.resolve({ ok: false, error: 'unknown_platform' });
    return this.deck({ op: 'platform', platform: p });
  }

  toggleOption(o) {
    if (!Object.prototype.hasOwnProperty.call(OVERLAY_OPTIONS, o)) return Promise.resolve({ ok: false, error: 'unknown_option' });
    return this.deck({ op: 'option', option: o });
  }

  /** Taille ('scale') ou opacité ('opacity') : ajoute `delta` (fraction, négatif pour diminuer). */
  adjust(key, delta) { return this.deck({ op: 'adjust', key, delta: Math.round(delta * 100) / 100 }); }

  /** Style d'overlay suivant (+1) ou précédent (−1). */
  style(dir) { return this.deck({ op: 'style', dir: dir < 0 ? -1 : 1 }); }

  /** Action de l'interface : 'playlists' ou 'move'. */
  ui(action) { return this.deck({ op: 'ui', action }); }

  toggle() { return this.command('toggle'); }
  next() { return this.command('next'); }
  prev() { return this.command('prev'); }

  /** Monte / baisse le volume d'un pas ; la valeur locale est mise à jour tout de suite (appuis rapides successifs). */
  async volume(delta) {
    const v = this.state && this.state.canVolume ? stepVolume(this.state.volume, delta) : null;
    if (v === null) return { ok: false, error: 'no_volume' };
    this.state = { ...this.state, volume: v };
    const r = await this.command('volume', { value: v });
    this.onChange();
    return r;
  }

  /** Résumé pour l'affichage des touches. */
  view() {
    if (this.noConfig) return { kind: 'noconfig' };
    if (!this.connected) return { kind: 'offline' };
    if (!this.extension) return { kind: 'noext', platform: this.platform };
    const s = this.state;
    if (!s || !s.title) return { kind: 'idle', platform: this.platform };
    return { kind: 'track', platform: this.platform, title: String(s.title), artist: s.artist ? String(s.artist) : '', playing: !!s.playing, cover: typeof s.cover === 'string' ? s.cover : null, volume: typeof s.volume === 'number' ? s.volume : null };
  }
}

// ---------- rendu des touches (SVG 144×144, envoyé tel quel avec setImage) ----------

const BG = '#16161d';
const FG = '#ffffff';
const DIM = '#6b6b7a';
const ACCENT = { deezer: '#a238ff', spotify: '#1db954' };

function esc(s) { return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c])); }

function svgUri(inner, accent) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144"><rect width="144" height="144" fill="${BG}"/>${accent ? `<rect y="136" width="144" height="8" fill="${accent}"/>` : ''}${inner}</svg>`;
  return 'data:image/svg+xml;charset=utf8,' + encodeURIComponent(svg);
}

const ICONS = {
  play: (c) => `<path d="M52 36 L108 72 L52 108 Z" fill="${c}"/>`,
  pause: (c) => `<rect x="46" y="38" width="16" height="68" rx="3" fill="${c}"/><rect x="82" y="38" width="16" height="68" rx="3" fill="${c}"/>`,
  next: (c) => `<path d="M40 38 L88 72 L40 106 Z" fill="${c}"/><rect x="94" y="38" width="12" height="68" rx="3" fill="${c}"/>`,
  previous: (c) => `<path d="M104 38 L56 72 L104 106 Z" fill="${c}"/><rect x="38" y="38" width="12" height="68" rx="3" fill="${c}"/>`,
  volup: (c) => `<path d="M30 58 H50 L72 38 V106 L50 86 H30 Z" fill="${c}"/><path d="M88 50 Q106 72 88 94" stroke="${c}" stroke-width="8" fill="none" stroke-linecap="round"/><path d="M100 36 Q130 72 100 108" stroke="${c}" stroke-width="8" fill="none" stroke-linecap="round"/>`,
  voldown: (c) => `<path d="M30 58 H50 L72 38 V106 L50 86 H30 Z" fill="${c}"/><path d="M92 54 Q108 72 92 90" stroke="${c}" stroke-width="8" fill="none" stroke-linecap="round"/>`,
  offline: (c) => `<circle cx="72" cy="72" r="34" stroke="${c}" stroke-width="8" fill="none"/><rect x="68" y="50" width="8" height="26" rx="3" fill="${c}"/><rect x="68" y="84" width="8" height="8" rx="3" fill="${c}"/>`,
};

/** Touche d'un interrupteur : nom de l'option + ON / OFF (vert / rouge). `on` indéfini = pas encore connu. */
function featureImage(id, view, on) {
  return switchImage(FEATURES[id] || id, view, on);
}

/** Touche d'interrupteur quelconque : libellé (2 lignes max) + ON / OFF. */
function switchImage(label, view, on) {
  if (view.kind === 'noconfig' || view.kind === 'offline') return keyImage('playpause', { kind: view.kind });
  const lines = wrap(label, 11, 2);
  const known = typeof on === 'boolean';
  const color = !known ? DIM : on ? '#1db954' : '#e5484d';
  const text = lines.map((l, i) => `<text x="72" y="${(lines.length === 1 ? 50 : 40) + i * 22}" font-family="Segoe UI,Arial" font-size="20" font-weight="700" text-anchor="middle" fill="${FG}">${esc(l)}</text>`).join('');
  const pill = `<rect x="22" y="86" width="100" height="40" rx="20" fill="${color}"/><circle cx="${on ? 102 : 42}" cy="106" r="15" fill="#fff"/>`
    + `<text x="${on ? 54 : 94}" y="113" font-family="Segoe UI,Arial" font-size="20" font-weight="700" text-anchor="middle" fill="#fff">${known ? (on ? 'ON' : 'OFF') : '…'}</text>`;
  return svgUri(text + pill, null);
}

const MORE_ICONS = {
  playlists: (c) => `<rect x="28" y="40" width="88" height="10" rx="5" fill="${c}"/><rect x="28" y="66" width="88" height="10" rx="5" fill="${c}"/><rect x="28" y="92" width="52" height="10" rx="5" fill="${c}"/><path d="M96 88 L96 112 L116 100 Z" fill="${c}"/>`,
  move: (c) => `<path d="M72 24 L88 44 H56 Z M72 120 L88 100 H56 Z M24 72 L44 56 V88 Z M120 72 L100 56 V88 Z" fill="${c}"/><circle cx="72" cy="72" r="9" fill="${c}"/>`,
  style: (c) => `<rect x="26" y="34" width="40" height="30" rx="6" fill="${c}"/><rect x="74" y="34" width="44" height="14" rx="5" fill="${c}"/><rect x="74" y="54" width="44" height="14" rx="5" fill="${c}" opacity="0.55"/><rect x="26" y="76" width="92" height="30" rx="6" fill="${c}" opacity="0.8"/>`,
};

/** Touche d'un réglage chiffré : titre, valeur en grand et signe (+ / −). `value` null = pas encore connue. */
function valueImage(title, value, sign, view) {
  if (view.kind === 'noconfig' || view.kind === 'offline') return keyImage('playpause', { kind: view.kind });
  const t = wrap(title, 12, 1)[0] || '';
  const v = value === null || value === undefined ? '…' : String(value);
  const plus = `<rect x="52" y="104" width="40" height="8" rx="4" fill="${FG}"/>` + (sign > 0 ? `<rect x="68" y="88" width="8" height="40" rx="4" fill="${FG}"/>` : '');
  const inner = `<text x="72" y="34" font-family="Segoe UI,Arial" font-size="19" font-weight="700" text-anchor="middle" fill="${DIM}">${esc(t)}</text>`
    + `<text x="72" y="82" font-family="Segoe UI,Arial" font-size="${v.length > 5 ? 30 : 38}" font-weight="700" text-anchor="middle" fill="${FG}">${esc(v)}</text>` + plus;
  return svgUri(inner, null);
}

/** Touche d'action (playlists, style, déplacer…) : icône + libellé ; `note` = petite ligne d'état (ex. style en cours). */
function actionImage(icon, label, note, view, on) {
  if (view.kind === 'noconfig' || view.kind === 'offline') return keyImage('playpause', { kind: view.kind });
  const color = on ? '#1db954' : FG;
  const inner = `<g transform="translate(25,4) scale(0.65)">${(MORE_ICONS[icon] || ICONS.offline)(color)}</g>`
    + `<text x="72" y="${note ? 106 : 118}" font-family="Segoe UI,Arial" font-size="19" font-weight="700" text-anchor="middle" fill="${FG}">${esc(wrap(label, 13, 1)[0] || '')}</text>`
    + (note ? `<text x="72" y="128" font-family="Segoe UI,Arial" font-size="16" text-anchor="middle" fill="${on ? '#1db954' : '#c8c8d2'}">${esc(wrap(note, 15, 1)[0])}</text>` : '');
  return svgUri(inner, null);
}

/** Image d'une touche d'action simple. kind : playpause | next | prev | volup | voldown. */
function keyImage(kind, view) {
  const accent = view.platform ? ACCENT[view.platform] : null;
  if (view.kind === 'noconfig' || view.kind === 'offline' || view.kind === 'noext') {
    return svgUri(ICONS.offline(DIM) + `<text x="72" y="128" font-family="Segoe UI,Arial" font-size="15" text-anchor="middle" fill="${DIM}">${view.kind === 'noext' ? 'Brave ?' : 'Appli ?'}</text>`, null);
  }
  let icon;
  if (kind === 'playpause') icon = view.kind === 'track' && view.playing ? ICONS.pause(FG) : ICONS.play(FG);
  else icon = (ICONS[kind] || ICONS.offline)(FG);
  return svgUri(icon, accent);
}

/** Coupe un texte en au plus `lines` lignes de `width` caractères (mots entiers si possible, « … » sinon). */
function wrap(text, width, lines) {
  const words = String(text).split(/\s+/).filter(Boolean);
  const out = [];
  let cur = '';
  for (const w0 of words) {
    let w = w0;
    while (w.length > width) { // mot trop long : on le coupe
      if (cur) { out.push(cur); cur = ''; }
      out.push(w.slice(0, width)); w = w.slice(width);
    }
    if (!cur) cur = w; else if ((cur + ' ' + w).length <= width) cur += ' ' + w; else { out.push(cur); cur = w; }
  }
  if (cur) out.push(cur);
  if (out.length > lines) {
    const kept = out.slice(0, lines);
    kept[lines - 1] = kept[lines - 1].slice(0, Math.max(0, width - 1)).trimEnd() + '…';
    return kept;
  }
  return out;
}

/** Touche « en cours » : pochette (si fournie en data-URI) en fond atténué + titre / artiste, ou état d'attente. */
function nowPlayingImage(view, coverDataUri) {
  if (view.kind === 'noconfig' || view.kind === 'offline' || view.kind === 'noext') return keyImage('playpause', view);
  const accent = ACCENT[view.platform] || null;
  if (view.kind === 'idle') {
    return svgUri(`<text x="72" y="68" font-family="Segoe UI,Arial" font-size="17" text-anchor="middle" fill="${DIM}">Aucune</text><text x="72" y="90" font-family="Segoe UI,Arial" font-size="17" text-anchor="middle" fill="${DIM}">lecture</text>`, accent);
  }
  const t = wrap(view.title, 13, 2);
  const a = wrap(view.artist, 16, 1);
  const bg = coverDataUri ? `<image href="${esc(coverDataUri)}" x="0" y="0" width="144" height="144" preserveAspectRatio="xMidYMid slice"/><rect width="144" height="144" fill="#000" opacity="0.62"/>` : '';
  const mark = view.playing ? '' : `<rect x="12" y="12" width="7" height="22" rx="2" fill="${FG}"/><rect x="25" y="12" width="7" height="22" rx="2" fill="${FG}"/>`;
  const lines = t.map((l, i) => `<text x="72" y="${58 + i * 21}" font-family="Segoe UI,Arial" font-size="19" font-weight="700" text-anchor="middle" fill="${FG}">${esc(l)}</text>`).join('')
    + a.map((l) => `<text x="72" y="${58 + t.length * 21 + 4}" font-family="Segoe UI,Arial" font-size="15" text-anchor="middle" fill="#d0d0d8">${esc(l)}</text>`).join('');
  return svgUri(bg + mark + lines, accent);
}

module.exports = { FEATURES, PLATFORMS, OVERLAY_OPTIONS, stepOf, switchImage, valueImage, actionImage, featureImage, Bridge, configDir, readBridgeConfig, stepVolume, keyImage, nowPlayingImage, wrap, VOLUME_STEP };
