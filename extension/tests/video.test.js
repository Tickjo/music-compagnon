// Test de page/video.js + page/youtube.js + page/twitch.js dans de faux lecteurs (vm) : node tests/video.test.js
'use strict';
const vm = require('vm'), fs = require('fs'), path = require('path'), assert = require('assert');

class Ev { constructor(type, init) { this.type = type; Object.assign(this, init || {}); } }
class FakeEl {
  constructor(attrs) { this.attrs = attrs || {}; this.l = {}; this.offsetParent = {}; this.textContent = ''; }
  getAttribute(k) { return this.attrs[k] === undefined ? null : String(this.attrs[k]); }
  addEventListener(t, f) { (this.l[t] = this.l[t] || []).push(f); }
  getClientRects() { return [1]; }
}

function build(site, opts) {
  opts = opts || {};
  const S = { posted: [], playing: true, t0: Date.now(), base: 30, total: 212, vol: 0.5, muted: false, title: 'Rick Roll', author: 'Rick Astley', videoId: 'dQw4w9WgXcQ', ad: false, nexts: 0, prevs: 0, live: false, playBroken: false, btnClicks: 0 };
  const cur = () => (S.playing ? S.base + (Date.now() - S.t0) / 1000 : S.base);
  const host = site === 'youtube' ? 'www.youtube.com' : 'www.twitch.tv';
  const pathname = opts.path || (site === 'youtube' ? '/watch' : '/ninja');
  const win = { location: { origin: 'https://' + host, href: 'https://' + host + pathname, hostname: host, pathname }, _l: {} };
  win.window = win;
  win.addEventListener = (t, f) => { (win._l[t] = win._l[t] || []).push(f); };
  win.postMessage = (m) => { S.posted.push(m); };

  const video = { tagName: 'VIDEO', readyState: 4, get paused() { return !S.playing; }, ended: false,
    get currentTime() { return cur(); }, set currentTime(v) { if (S.playBroken) return; S.base = v; S.t0 = Date.now(); },
    get duration() { return S.live ? Infinity : S.total; },
    get volume() { return S.vol; }, set volume(v) { S.vol = v; },
    get muted() { return S.muted; }, set muted(v) { S.muted = v; },
    play() { if (S.playBroken) return Promise.resolve(); S.base = cur(); S.playing = true; S.t0 = Date.now(); return Promise.resolve(); },
    pause() { if (S.playBroken) return; S.base = cur(); S.playing = false; S.t0 = Date.now(); } };
  const classes = new Set();
  const moviePlayer = { classList: { contains: (c) => (c === 'ad-showing' ? S.ad : false) },
    getVideoData: () => ({ title: S.title, author: S.author, video_id: S.videoId, isLive: S.live }),
    loadVideoById(o) { S.opened = o; S.videoId = o.videoId; S.title = 'Autre vidéo'; S.base = o.startSeconds; S.t0 = Date.now(); }, setVolume(v) { S.vol = v / 100; }, unMute() { S.muted = false; }, nextVideo() { S.nexts++; S.title = 'Suivante'; S.base = 0; S.t0 = Date.now(); }, previousVideo() { S.prevs++; } };
  const nextBtn = new FakeEl(); nextBtn.click = () => { S.btnClicks++; S.title = 'Vidéo suivante'; S.base = 0; S.t0 = Date.now(); };
  const prevBtn = new FakeEl(); prevBtn.click = () => { S.prevs++; S.title = 'Vidéo précédente'; };
  if (opts.noNextButton) nextBtn.offsetParent = null, nextBtn.getClientRects = () => [];
  const twPlay = new FakeEl(); twPlay.click = () => { if (S.playBroken) return; S.base = cur(); S.playing = !S.playing; S.t0 = Date.now(); };
  const streamTitle = new FakeEl(); streamTitle.textContent = '  🔴 Ranked   grind  ';

  const sel = {
    youtube: { '#movie_player video.html5-main-video': video, 'video.html5-main-video': video, video, '.ytp-next-button': opts.noNextBtnAtAll ? null : nextBtn, '.ytp-prev-button': prevBtn },
    twitch: { '.video-player video': video, video, '[data-a-target="stream-title"]': streamTitle, '[data-a-target="player-play-pause-button"]': opts.noPlayBtn ? null : twPlay },
  }[site];
  const doc = {
    title: site === 'twitch' ? 'Ninja - Twitch' : 'Rick Roll - YouTube',
    addEventListener() {}, 
    getElementById: (id) => (site === 'youtube' && id === 'movie_player' ? moviePlayer : null),
    querySelector: (s) => (s in sel ? sel[s] : null),
    querySelectorAll: () => [video],
  };
  const mediaSession = { get metadata() { return opts.noMeta ? null : { title: S.title, artist: S.author, album: '', artwork: [{ src: 'https://i.ytimg.com/vi/x/default.jpg', sizes: '120x90' }, { src: 'https://i.ytimg.com/vi/x/maxres.jpg', sizes: '1280x720' }] }; }, playbackState: 'playing' };
  S.mediaSession = mediaSession;
  const sandbox = { window: win, document: doc, console: { debug() {}, warn(...a) { if (process.env.DBG) console.error(...a); }, log() {} }, Date, Math, Promise, JSON, Object, isFinite, parseInt, parseFloat, Number, String, Set, Array, RegExp,
    setInterval, setTimeout, clearInterval, HTMLMediaElement: { prototype: { play() {} } }, navigator: { mediaSession }, location: win.location, MouseEvent: Ev, Event: Ev };
  Object.assign(win, sandbox); win.document = doc;
  vm.createContext(sandbox);
  const dir = path.join(__dirname, '..', 'page');
  vm.runInContext(fs.readFileSync(path.join(dir, 'video.js'), 'utf8'), sandbox);
  vm.runInContext(fs.readFileSync(path.join(dir, site + '.js'), 'utf8'), sandbox);
  return { S, win, video };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const lastState = (S) => [...S.posted].reverse().map((m) => m.payload).find((p) => p && p.kind === 'state').state;
const send = (win, id, action, extra) => win._l.message.forEach((f) => f({ source: win, data: { channel: '__MO_CMD__', cmd: Object.assign({ id, action }, extra) } }));
async function result(S, id) { for (let i = 0; i < 60; i++) { const r = S.posted.map((m) => m.payload).find((p) => p && p.kind === 'result' && p.id === id); if (r) return r; await sleep(100); } return null; }
let n = 0; const ok = (m) => console.log(`  ok ${++n} - ${m}`);

(async () => {
  // ── YouTube ──
  { const { S } = build('youtube'); await sleep(1200); const st = lastState(S);
    assert.strictEqual(st.provider, 'youtube'); assert.strictEqual(st.title, 'Rick Roll'); assert.strictEqual(st.artist, 'Rick Astley');
    assert.strictEqual(st.cover, 'https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg'); assert.strictEqual(st.playing, true); assert.strictEqual(st.url, 'https://www.youtube.com/watch?v=dQw4w9WgXcQ');
    assert.strictEqual(st.duration, 212); assert.ok(Math.abs(st.position - 31) < 2.5); assert.strictEqual(st.canSeek, true);
    assert.strictEqual(st.canVolume, true); assert.ok(Math.abs(st.volume - 0.5) < 0.01); assert.strictEqual(st.live, false);
    ok('YouTube : état complet (titre, chaîne, pochette, position, durée, volume)'); }
  { const { S } = build('youtube', { path: '/' }); await sleep(1200); const st = lastState(S);
    assert.strictEqual(st.title, null); assert.strictEqual(st.playing, false);
    ok('YouTube : page d\'accueil (aucune vidéo regardée) → pas de titre, pas de lecture'); }
  { const { S } = build('youtube', { path: '/watch' }); S.ad = true; await sleep(1200); let st = lastState(S);
    assert.strictEqual(st.ad, true); assert.strictEqual(st.canSeek, false); assert.strictEqual(st.duration, 0);
    ok('YouTube : publicité détectée (pas de position / durée de la pub)');
    S.ad = false; await sleep(1200); st = lastState(S); assert.strictEqual(st.ad, false); assert.ok(st.duration > 0); }
  { const { S } = build('youtube'); S.live = true; await sleep(1200); const st = lastState(S);
    assert.strictEqual(st.live, true); assert.strictEqual(st.duration, 0); assert.strictEqual(st.canSeek, false);
    ok('YouTube : direct → pas de barre de position'); }
  { const { S, win } = build('youtube'); await sleep(400);
    send(win, 1, 'pause'); let r = await result(S, 1); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(S.playing, false);
    send(win, 2, 'play'); r = await result(S, 2); assert.ok(r && r.ok); assert.strictEqual(S.playing, true);
    send(win, 3, 'toggle'); r = await result(S, 3); assert.ok(r && r.ok); assert.strictEqual(S.playing, false);
    ok('YouTube : play / pause / toggle vérifiés par l\'état réel'); }
  { const { S, win } = build('youtube'); await sleep(400);
    send(win, 4, 'next'); const r = await result(S, 4); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(S.btnClicks, 1); assert.strictEqual(S.title, 'Vidéo suivante');
    ok('YouTube : suivant (bouton du lecteur, titre changé)'); }
  { const { S, win } = build('youtube', { noNextButton: true }); await sleep(400);
    send(win, 5, 'next'); const r = await result(S, 5); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(S.nexts, 1);
    ok('YouTube : suivant sans bouton visible → repli sur nextVideo() du lecteur'); }
  { const { S, win } = build('youtube'); await sleep(2500); // > 3 s écoulées : précédent = retour au début
    send(win, 7, 'prev'); const r = await result(S, 7); assert.ok(r && r.ok, JSON.stringify(r)); assert.ok(S.base < 3 && S.playing);
    ok('YouTube : précédent après 3 s = retour au début de la vidéo'); }
  { const { S, win } = build('youtube'); await sleep(400);
    send(win, 8, 'seek', { seconds: 120 }); const r = await result(S, 8); assert.ok(r && r.ok, JSON.stringify(r)); assert.ok(Math.abs(S.base - 120) < 4);
    ok('YouTube : seek'); }
  { const { S, win } = build('youtube'); await sleep(400);
    send(win, 9, 'volume', { value: 0.8 }); let r = await result(S, 9); assert.ok(r && r.ok, JSON.stringify(r)); assert.ok(Math.abs(S.vol - 0.8) < 0.01);
    S.muted = true; send(win, 10, 'volume', { value: 0.3 }); r = await result(S, 10); assert.ok(r && r.ok); assert.strictEqual(S.muted, false);
    ok('YouTube : volume (et fin du mode muet)'); }
  { const { S, win } = build('youtube'); S.playBroken = true; await sleep(300);
    send(win, 11, 'pause'); const r = await result(S, 11); assert.ok(r && !r.ok && r.error === 'state_unchanged', JSON.stringify(r));
    ok('YouTube : commande sans effet → erreur explicite, pas de faux succès'); }
  { const { S, win } = build('youtube', { path: '/' }); await sleep(300);
    send(win, 12, 'toggle'); const r = await result(S, 12); assert.ok(r && !r.ok && r.error === 'no_youtube_tab', JSON.stringify(r));
    ok('YouTube : aucune vidéo → erreur explicite'); }
  { const { S, win } = build('youtube'); await sleep(300);
    for (const [i, a] of [[13, 'getPlaylists'], [14, 'playTrack'], [15, 'playPlaylist'], [16, 'getTracks']]) { send(win, i, a); const r = await result(S, i); assert.ok(r && !r.ok && r.error === 'unsupported_platform', a); }
    send(win, 17, 'format-c'); const r = await result(S, 17); assert.ok(r && !r.ok && r.error === 'unknown_action');
    ok('YouTube : playlists / actions inconnues refusées'); }

  { const { S, win } = build('youtube'); await sleep(400);
    send(win, 30, 'openTrack', { provider: 'youtube', trackId: 'abcdefghijk', seconds: 42.5 }); const r = await result(S, 30);
    assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(JSON.stringify(S.opened), JSON.stringify({ videoId: 'abcdefghijk', startSeconds: 42.5 }));
    send(win, 31, 'openTrack', { provider: 'youtube', trackId: '../../x"><b>', seconds: 1 }); const bad = await result(S, 31);
    assert.ok(bad && !bad.ok && bad.error === 'bad_track_id', JSON.stringify(bad));
    send(win, 32, 'openTrack', { provider: 'youtube', trackId: 'abcdefghijk', seconds: -5 }); await result(S, 32); assert.strictEqual(S.opened.startSeconds, 0, 'seconde bornée');
    ok('YouTube : openTrack lance la vidéo à la bonne seconde, identifiant mal formé refusé'); }

  // ── Twitch ──
  { const { S } = build('twitch'); S.live = true; await sleep(1200); const st = lastState(S);
    assert.strictEqual(st.provider, 'twitch'); assert.strictEqual(st.title, '🔴 Ranked grind'); assert.strictEqual(st.artist, 'Ninja');
    assert.strictEqual(st.cover, 'https://static-cdn.jtvnw.net/previews-ttv/live_user_ninja-440x248.jpg'); assert.strictEqual(st.playing, true); assert.strictEqual(st.url, 'https://www.twitch.tv/ninja');
    assert.strictEqual(st.live, true); assert.strictEqual(st.canSeek, false); assert.strictEqual(st.duration, 0); assert.strictEqual(st.canVolume, true);
    ok('Twitch : direct (titre du stream, chaîne, miniature, pas de barre de position)'); }
  { const { S } = build('twitch', { path: '/videos/123456789', noMeta: true }); await sleep(1200); const st = lastState(S);
    assert.strictEqual(st.live, false); assert.strictEqual(st.duration, 212); assert.strictEqual(st.canSeek, true); assert.strictEqual(st.cover, null);
    ok('Twitch : rediffusion (position et durée, pas de miniature de direct)'); }
  { const { S } = build('twitch', { path: '/directory' }); await sleep(1200); const st = lastState(S);
    assert.strictEqual(st.title, null); assert.strictEqual(st.playing, false);
    ok('Twitch : page « directory » → rien à afficher'); }
  { const { S, win } = build('twitch'); S.live = true; await sleep(400);
    send(win, 1, 'pause'); let r = await result(S, 1); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(S.playing, false);
    send(win, 2, 'toggle'); r = await result(S, 2); assert.ok(r && r.ok); assert.strictEqual(S.playing, true);
    ok('Twitch : lecture / pause via le bouton du lecteur'); }
  { const { S, win } = build('twitch', { noPlayBtn: true }); S.live = true; await sleep(400);
    send(win, 3, 'pause'); const r = await result(S, 3); assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(S.playing, false);
    ok('Twitch : sans bouton connu → repli sur <video>.pause()'); }
  { const { S, win } = build('twitch'); S.live = true; await sleep(400);
    send(win, 4, 'next'); let r = await result(S, 4); assert.ok(r && !r.ok && r.error === 'no_next_control', JSON.stringify(r));
    send(win, 5, 'prev'); r = await result(S, 5); assert.ok(r && !r.ok && r.error === 'no_prev_control');
    send(win, 6, 'seek', { seconds: 10 }); r = await result(S, 6); assert.ok(r && !r.ok && r.error === 'cannot_seek');
    send(win, 7, 'volume', { value: 0.2 }); r = await result(S, 7); assert.ok(r && r.ok); assert.ok(Math.abs(S.vol - 0.2) < 0.01);
    ok('Twitch : suivant / précédent / seek (direct) refusés explicitement ; volume OK'); }
  console.log(`\nvideo.js (YouTube + Twitch) : ${n} groupes de tests OK`);
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
