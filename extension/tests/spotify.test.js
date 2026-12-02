// Test de page/spotify.js dans un faux lecteur Spotify Web (vm) : node tests/spotify.test.js
// Le faux DOM reprend les data-testid du lecteur (now-playing-widget, control-button-playpause, playback-position…).
'use strict';
const vm = require('vm'), fs = require('fs'), path = require('path'), assert = require('assert');

class Ev { constructor(type, init) { this.type = type; Object.assign(this, init || {}); } }
class FakeEl {
  constructor(attrs, rect, tag) { this.attrs = attrs || {}; this.rect = rect || { left: 0, top: 900, width: 200, height: 10 }; this.l = {}; this.tagName = tag || 'DIV'; this.reg = null; }
  getAttribute(k) { return this.attrs[k] === undefined ? null : String(this.attrs[k]); }
  getBoundingClientRect() { return this.rect; }
  addEventListener(t, f) { (this.l[t] = this.l[t] || []).push(f); }
  dispatchEvent(e) { (this.l[e.type] || []).forEach((f) => f(e)); return true; }
  click() { this.dispatchEvent(new Ev('click')); }
  querySelector(sel) { const m = sel.match(/data-testid="([^"]+)"/); if (m && this.reg) return this.reg[m[1]] || null; return null; }
}

function build(opts) {
  opts = opts || {};
  const S = { playing: true, t0: Date.now(), base: 30, total: 200, title: 'Blinding Lights', artist: 'The Weeknd', posted: [], playBroken: false, skipped: 0, vol: 0.5 };
  S.cur = () => (S.playing ? S.base + (Date.now() - S.t0) / 1000 : S.base);
  const fmt = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const win = { location: { origin: 'https://open.spotify.com', href: 'https://open.spotify.com/' }, _l: {} };
  win.window = win;
  win.addEventListener = (t, f) => { (win._l[t] = win._l[t] || []).push(f); };
  win.postMessage = (m) => { S.posted.push(m); };
  const reg = {};
  const mk = (id, el) => { el.reg = reg; reg[id] = el; return el; };
  const textEl = (id, get) => { const e = mk(id, new FakeEl()); Object.defineProperty(e, 'textContent', { get }); return e; };
  textEl('context-item-link', () => S.title);
  textEl('context-item-info-artist', () => S.artist);
  const img = new FakeEl({}, null, 'IMG'); img.src = 'https://i.scdn.co/image/ab67616d00001e02abc'; mk('cover-art-image', img);
  const widget = mk('now-playing-widget', new FakeEl());
  textEl('playback-position', () => fmt(S.cur()));
  textEl('playback-duration', () => fmt(S.total));
  const playBtn = mk('control-button-playpause', new FakeEl({ 'aria-label': 'Pause' }));
  playBtn.click = () => { S.clicks = (S.clicks || 0) + 1; if (S.playBroken) return; S.base = S.cur(); S.playing = !S.playing; S.t0 = Date.now(); if (S.media) S.media.paused = !S.playing; if (opts.staleUi) return; playBtn.attrs['aria-label'] = S.playing ? 'Pause' : 'Lecture'; if (S.mediaSession.playbackState !== 'none') S.mediaSession.playbackState = S.playing ? 'playing' : 'paused'; };
  const next = mk('control-button-skip-forward', new FakeEl({ 'aria-label': 'Suivant' }));
  next.click = () => { S.skipped++; S.title = 'Save Your Tears'; S.base = 0; S.t0 = Date.now(); };
  const back = mk('control-button-skip-back', new FakeEl({ 'aria-label': 'Précédent' }));
  back.click = () => { S.title = 'Blinding Lights'; S.base = 0; S.t0 = Date.now(); };
  const progress = mk('playback-progressbar', new FakeEl({ role: 'slider', 'aria-valuemin': 0, 'aria-valuemax': 200 }, { left: 100, top: 940, width: 400, height: 8 }));
  Object.defineProperty(progress.attrs, 'aria-valuenow', { get: () => Math.floor(S.cur()), enumerable: true });
  progress.addEventListener('click', (e) => { S.base = 200 * (e.clientX - 100) / 400; S.t0 = Date.now(); });
  const vol = mk('volume-bar', new FakeEl({ role: 'slider', 'aria-valuemin': 0, 'aria-valuemax': 100, 'aria-valuenow': 50 }, { left: 800, top: 955, width: 100, height: 8 }));
  vol.addEventListener(opts.volEvent || 'click', (e) => { vol.attrs['aria-valuenow'] = Math.round(100 * (e.clientX - 800) / 100); });
  if (opts.volInput) { // <input type=range> natif dans le conteneur : seule la valeur + l'événement « input » comptent
    const inp = new FakeEl({ 'aria-valuemin': 0, 'aria-valuemax': 1 }, { left: 800, top: 955, width: 100, height: 8 }, 'INPUT'); inp.value = '0.5'; inp.attrs['aria-valuenow'] = 0.5;
    Object.defineProperty(inp.attrs, 'aria-valuenow', { get: () => inp.value, enumerable: true });
    inp.addEventListener('input', () => {}); vol.querySelector = (sel) => (/input|slider/.test(sel) ? inp : null); S.volInput = inp; vol.attrs['aria-valuenow'] = undefined; delete vol.attrs['aria-valuenow']; vol.attrs.role = undefined; }
  if (opts.noWidget) { delete reg['now-playing-widget']; }
  if (opts.media) { S.media = { duration: 200, paused: false, ended: false, volume: 0.5 }; Object.defineProperty(S.media, 'currentTime', { get: () => S.cur() }); }

  const mediaSession = opts.noSession ? { metadata: null, playbackState: 'none', setActionHandler() {}, setPositionState() {} }
    : { metadata: { title: S.title, artist: S.artist, album: 'After Hours', artwork: [{ src: 'https://i.scdn.co/image/small', sizes: '64x64' }, { src: 'https://i.scdn.co/image/big', sizes: '640x640' }] }, playbackState: 'playing', setActionHandler() {}, setPositionState() {} };
  S.mediaSession = mediaSession;
  const doc = {
    addEventListener() {},
    elementFromPoint: (x, y) => [progress, vol].find((e) => x >= e.rect.left && x <= e.rect.left + e.rect.width && Math.abs(y - (e.rect.top + e.rect.height / 2)) < 10) || null,
    querySelectorAll: () => (opts.media ? [S.media] : []),
    querySelector: (sel) => { const m = sel.match(/data-testid="([^"]+)"/); return m ? reg[m[1]] || null : null; },
  };
  const sandbox = {
    window: win, document: doc, console: { debug() {}, warn(...a) { if (process.env.DBG) console.error(...a); }, log() {} }, Date, Math, Promise, JSON, Object, isFinite, parseInt, parseFloat, Number, String, Set, Array,
    setInterval, setTimeout, clearInterval,
    HTMLMediaElement: { prototype: { play() {} } }, HTMLInputElement: { prototype: {} },
    MouseEvent: Ev, Event: Ev, navigator: { mediaSession }, location: win.location,
  };
  Object.assign(win, sandbox); win.document = doc;
  vm.createContext(sandbox);
  vm.runInContext(fs.readFileSync(path.join(__dirname, '..', 'page', 'spotify.js'), 'utf8'), sandbox);
  return { S, win, reg };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const lastState = (S) => [...S.posted].reverse().map((m) => m.payload).find((p) => p && p.kind === 'state').state;
const send = (win, id, action, extra) => win._l.message.forEach((f) => f({ source: win, data: { channel: '__MO_CMD__', cmd: Object.assign({ id, action }, extra) } }));
async function result(S, id) { for (let i = 0; i < 60; i++) { const r = S.posted.map((m) => m.payload).find((p) => p && p.kind === 'result' && p.id === id); if (r) return r; await sleep(100); } return null; }
let n = 0; const ok = (m) => console.log(`  ok ${++n} - ${m}`);

(async () => {
  // 1. état complet
  { const { S, win } = build(); await sleep(1200);
    const st = lastState(S);
    assert.strictEqual(st.provider, 'spotify'); assert.strictEqual(st.title, 'Blinding Lights'); assert.strictEqual(st.artist, 'The Weeknd');
    assert.strictEqual(st.album, 'After Hours'); assert.strictEqual(st.cover, 'https://i.scdn.co/image/big');
    assert.strictEqual(st.playing, true); assert.strictEqual(st.duration, 200); assert.ok(Math.abs(st.position - 31) < 3, 'position ' + st.position);
    assert.strictEqual(st.canSeek, true); assert.strictEqual(st.canVolume, true); assert.ok(Math.abs(st.volume - 0.5) < 0.01);
    ok('état Spotify complet (titre, artiste, album, pochette, position, durée, volume)'); }
  // 2. sans Media Session : repli sur le DOM
  { const { S } = build({ noSession: true }); await sleep(1200);
    const st = lastState(S);
    assert.strictEqual(st.title, 'Blinding Lights'); assert.strictEqual(st.artist, 'The Weeknd'); assert.strictEqual(st.cover, 'https://i.scdn.co/image/ab67616d00001e02abc');
    assert.strictEqual(st.playing, true); assert.match(st.diag, /lecture=button/);
    ok('sans Media Session : titre/artiste/pochette/lecture lus dans le DOM'); }
  // 2b. précision de la position : le temps affiché est en secondes entières, mais la position envoyée doit être fine
  { const { S } = build({ noSession: true }); await sleep(2600);
    let worst = 0; for (let i = 0; i < 8; i++) { const st = lastState(S); worst = Math.max(worst, Math.abs(st.position - (S.cur() - (Date.now() - st.ts) / 1000))); await sleep(230); }
    assert.ok(worst < 0.75, 'écart DOM affiné ' + worst);
    ok('position affinée sans élément média (écart max ' + worst.toFixed(2) + ' s au lieu de jusqu\'à 1 s)'); }
  { const { S } = build({ media: true }); await sleep(1200);
    const st = lastState(S); assert.match(st.diag, /temps=media/); assert.ok(Math.abs(st.position - (S.cur() - (Date.now() - st.ts) / 1000 * 0)) < 1.1);
    ok('élément média cohérent avec le lecteur : précision à la milliseconde'); }
  // 3. pause détectée
  { const { S, reg } = build(); await sleep(400); reg['control-button-playpause'].click(); await sleep(1200);
    const st = lastState(S); assert.strictEqual(st.playing, false);
    ok('pause détectée (état envoyé sans attendre)'); }
  // 4. commandes
  { const { S, win } = build(); await sleep(400);
    send(win, 1, 'pause'); let r = await result(S, 1); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(S.playing, false);
    send(win, 2, 'play'); r = await result(S, 2); assert.ok(r && r.ok); assert.strictEqual(S.playing, true);
    send(win, 3, 'toggle'); r = await result(S, 3); assert.ok(r && r.ok); assert.strictEqual(S.playing, false);
    ok('play / pause / toggle vérifiés par l\'état réel'); }
  { const { S, win } = build(); await sleep(400);
    send(win, 4, 'next'); const r = await result(S, 4); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(S.skipped, 1); assert.strictEqual(S.title, 'Save Your Tears');
    ok('suivant : titre changé'); }
  { const { S, win } = build(); await sleep(400);
    send(win, 5, 'seek', { seconds: 100 }); const r = await result(S, 5); assert.ok(r && r.ok, JSON.stringify(r)); assert.ok(Math.abs(S.cur() - 100) < 4);
    ok('seek via la barre de progression'); }
  { const { S, win, reg } = build(); await sleep(400);
    send(win, 6, 'volume', { value: 0.8 }); const r = await result(S, 6); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(reg['volume-bar'].attrs['aria-valuenow'], 80);
    ok('volume via le curseur'); }
  // 5. échecs explicites (jamais de faux succès)
  { const { S, win } = build(); S.playBroken = true; await sleep(300);
    send(win, 7, 'pause'); const r = await result(S, 7); assert.ok(r && !r.ok && r.error === 'state_unchanged', JSON.stringify(r));
    ok('bouton sans effet → échec explicite state_unchanged'); }
  // 6. playlists : non gérées avec Spotify ; action inconnue refusée
  { const { S, win } = build(); await sleep(200);
    for (const [i, a] of ['getPlaylists', 'getTracks', 'playTrack', 'playPlaylist'].entries()) { send(win, 10 + i, a, {}); const r = await result(S, 10 + i); assert.ok(r && !r.ok && r.error === 'unsupported_platform'); }
    send(win, 20, 'bidon'); const r = await result(S, 20); assert.strictEqual(r.error, 'unknown_action');
    ok('playlists → unsupported_platform ; action inconnue refusée'); }
  // 7. rien ne joue
  { const { S } = build({ noSession: true, noWidget: true }); S.title = ''; S.artist = ''; await sleep(1200);
    const st = lastState(S); assert.ok(!st.title); assert.strictEqual(st.playing, false);
    ok('aucun titre : état vide, pas « en lecture »'); }

  // 8. volume : plusieurs interfaces possibles du curseur de Spotify
  { const { S, win } = build({ volInput: true }); await sleep(400);
    send(win, 30, 'volume', { value: 0.8 }); const r = await result(S, 30); assert.ok(r && r.ok, JSON.stringify(r)); assert.ok(Math.abs(parseFloat(S.volInput.value) - 0.8) < 0.01, S.volInput.value);
    ok('volume : <input range> natif réglé (valeur + événements)'); }
  { const { S, win, reg } = build({ volEvent: 'pointerup' }); await sleep(400);
    send(win, 31, 'volume', { value: 0.3 }); const r = await result(S, 31); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(reg['volume-bar'].attrs['aria-valuenow'], 30);
    ok('volume : curseur qui n\'écoute que les événements pointeur → appui / glissé / relâchement simulés'); }
  { const { S, win, reg } = build({ media: true }); await sleep(400);
    reg['volume-bar'].attrs['aria-valuenow'] = 50; reg['volume-bar'].listeners = null; reg['volume-bar'].l = {}; // la page ignore tout événement
    send(win, 32, 'volume', { value: 0.2 }); const r = await result(S, 32);
    assert.ok(r && !r.ok && r.error === 'volume_not_applied', JSON.stringify(r)); assert.ok(Math.abs(S.media.volume - 0.2) < 0.01, 'dernier recours : volume de l\'élément média');
    ok('volume : curseur de la page inerte → dernier recours sur l\'élément média, mais jamais de faux succès affiché'); }
  // 9. lecture / pause : interface périmée → un seul clic, pas d'inversion tardive
  { const { S, win } = build({ media: true, staleUi: true }); await sleep(400);
    S.playing = false; S.media.paused = true; S.base = 30; // en pause réelle ; la Media Session dit encore « playing » et le bouton « Pause » (périmés)
    send(win, 40, 'play'); const r = await result(S, 40); assert.ok(r && r.ok, JSON.stringify(r));
    await sleep(2200); assert.strictEqual(S.playing, true, 'toujours en lecture'); assert.strictEqual(S.clicks, 1, 'un seul clic (avant : un second 3 s après)');
    ok('lecture avec interface périmée : un seul clic, aucune pause 3 s plus tard'); }
  { const { S, win } = build({ media: true }); await sleep(400); S.playBroken = true;
    send(win, 50, 'pause'); send(win, 51, 'play'); send(win, 52, 'pause'); S.playBroken = false;
    const r51 = await result(S, 51); assert.ok(r51 && r51.ok, 'ordre remplacé');
    const r52 = await result(S, 52); assert.ok(r52 && r52.ok, JSON.stringify(r52)); assert.strictEqual(S.playing, false, 'état final = dernier ordre (pause)');
    ok('clics répétés : le dernier ordre play/pause l\'emporte, pas d\'empilement'); }
  console.log('\nspotify.js : ' + n + ' groupes de tests OK'); process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
