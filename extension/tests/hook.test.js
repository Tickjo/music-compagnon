// Test de page/hook.js dans un faux Deezer (vm) : node tests/hook.test.js
// Le faux lecteur n'a PAS d'élément <audio> (comme le vrai Deezer chez l'utilisateur) : état lu sur la
// barre de progression, lecture déduite du bouton, volume via un curseur personnalisé.
'use strict';
const vm = require('vm'), fs = require('fs'), path = require('path'), assert = require('assert');

class Ev { constructor(type, init) { this.type = type; Object.assign(this, init || {}); } }
class FakeEl {
  constructor(attrs, rect) { this.attrs = attrs || {}; this.rect = rect || { left: 0, top: 900, width: 200, height: 10 }; this.l = {}; this.children = []; this.tagName = 'DIV'; this.parentElement = null; }
  getAttribute(k) { return this.attrs[k] === undefined ? null : String(this.attrs[k]); }
  getBoundingClientRect() { return this.rect; }
  addEventListener(t, f) { (this.l[t] = this.l[t] || []).push(f); }
  dispatchEvent(e) { (this.l[e.type] || []).forEach((f) => f(e)); return true; }
  click() { this.dispatchEvent(new Ev('click')); }
  closest() { return this.rowEl || this; }
  querySelectorAll() { return this.children; }
  scrollIntoView() {}
}

function build() {
  const S = { playing: true, t0: Date.now(), base: 45, progressBroken: false, volumeBroken: false, playBroken: false, title: 'Monstruo', history: [], backCalled: 0, trackRows: [], playerLinks: [] };
  const win = { location: { origin: 'https://www.deezer.com', pathname: '/fr/profile/1', search: '', hash: '', href: 'https://www.deezer.com/fr/profile/1' }, innerHeight: 1000, _l: {} };
  win.window = win;
  win.addEventListener = (t, f) => { (win._l[t] = win._l[t] || []).push(f); };
  win.dispatchEvent = (e) => { (win._l[e.type] || []).forEach((f) => f(e)); return true; };
  win.postMessage = (m) => { S.posted.push(m); };
  S.posted = [];

  const playBtn = new FakeEl({ 'aria-label': 'Pause' }, { left: 500, top: 950, width: 30, height: 30 });
  playBtn.click = () => { if (S.playBroken) return; S.playing = !S.playing; if (!S.playing) S.base = S.cur(); S.t0 = Date.now(); playBtn.attrs['aria-label'] = S.playing ? 'Pause' : 'Lecture'; };
  const shuffle = new FakeEl({ 'aria-label': 'Lecture aléatoire' }, { left: 300, top: 950, width: 30, height: 30 });
  shuffle.click = () => { S.shuffleClicked = (S.shuffleClicked || 0) + 1; };
  const rowBtn = new FakeEl({ 'aria-label': 'Écouter Kawaikute Gomen par Ado' }, { left: 20, top: 920, width: 20, height: 20 });
  rowBtn.click = () => { S.rowClicked = (S.rowClicked || 0) + 1; };
  const nextBtn = new FakeEl({ 'aria-label': 'Suivant' }, { left: 560, top: 950, width: 30, height: 30 });
  S.nextBtn = nextBtn;
  S.cur = () => (S.playing ? S.base + (Date.now() - S.t0) / 1000 : S.base);

  const progress = new FakeEl({ role: 'slider', 'aria-valuemin': 0, 'aria-valuemax': 183, 'aria-label': '' }, { left: 100, top: 940, width: 400, height: 8 });
  Object.defineProperty(progress.attrs, 'aria-valuenow', { get: () => Math.floor(S.cur()), enumerable: true });
  progress.addEventListener('click', (e) => { if (S.progressBroken) return; S.base = 183 * (e.clientX - 100) / 400; S.t0 = Date.now(); });
  const volume = new FakeEl({ role: 'slider', 'aria-valuemin': 0, 'aria-valuemax': 100, 'aria-label': 'Volume', 'aria-valuenow': 50 }, { left: 800, top: 955, width: 100, height: 8 });
  volume.addEventListener('click', (e) => { if (!S.volumeBroken) volume.attrs['aria-valuenow'] = Math.round(100 * (e.clientX - 800) / 100); });

  const metadata = { title: S.title, artist: 'Ado', album: 'Monstruo', artwork: [{ src: 'https://cdn-images.dzcdn.net/images/cover/abc/56x56-000000-80-0-0.jpg', sizes: '56x56' }] };
  const mediaSession = { metadata, playbackState: 'none', setActionHandler() {}, setPositionState() {} };
  const scroller = { scrollTop: 0, clientHeight: 800, scrollHeight: 800 };

  const doc = {
    title: 'Deezer', body: {}, documentElement: {}, scrollingElement: scroller, readyState: 'complete',
    addEventListener() {},
    createTreeWalker: () => ({ nextNode: () => null }),
    elementFromPoint: (x, y) => [progress, volume].find((e) => x >= e.rect.left && x <= e.rect.left + e.rect.width && Math.abs(y - (e.rect.top + e.rect.height / 2)) < 10) || null,
    querySelectorAll: (sel) => {
      if (sel === 'audio, video') return S.audio || [];
      if (sel.includes('slider')) return [progress, volume];
      if (sel.includes('button[aria-label]')) return [shuffle, rowBtn, playBtn, nextBtn];
      const m = sel.match(/\/track\/(\d+)/);
      if (m) return [...S.trackRows, ...S.playerLinks].filter((a) => a.attrs.href.includes(m[1]));
      return [];
    },
    querySelector: (sel) => (sel.includes('/track/') ? (S.trackRows[0] || null) : null),
  };
  const sandbox = {
    window: win, document: doc, console: { debug() {}, warn(...a) { if (process.env.DBG) console.error(...a); }, log() {} }, Date, Math, Promise, JSON, Object, Symbol, isFinite, parseInt, parseFloat, Number, String, Set, Array,
    setInterval, setTimeout, clearInterval, NodeFilter: { SHOW_TEXT: 4 },
    HTMLMediaElement: { prototype: { play() {} } }, HTMLInputElement: { prototype: {} },
    MouseEvent: Ev, PointerEvent: Ev, Event: Ev, PopStateEvent: Ev,
    navigator: { mediaSession }, location: win.location, sessionStorage: {},
    getComputedStyle: () => ({ overflowY: 'visible' }),
    history: {
      state: null,
      pushState(_s, _t, p) { S.history.push(p); win.location.pathname = p; },
      back() { S.backCalled++; },
    },
  };
  Object.assign(win, sandbox); win.document = doc;
  vm.createContext(sandbox);
  // Navigation SPA simulée : à popstate vers /playlist/…, la page affiche des lignes de titres
  win.addEventListener('popstate', () => {
    if (/\/playlist\//.test(win.location.pathname)) {
      const row = new FakeEl({}, { left: 0, top: 200, width: 600, height: 40 });
      const a = new FakeEl({ href: '/fr/track/777' }, { left: 10, top: 200, width: 100, height: 20 });
      const rowBtn = new FakeEl({ 'aria-label': 'Lecture' }, { left: 0, top: 200, width: 20, height: 20 });
      rowBtn.click = () => { metadata.title = 'Autre titre'; S.base = 0; S.t0 = Date.now(); S.playing = true; playBtn.attrs['aria-label'] = 'Pause'; S.playerLinks.push(new FakeEl({ href: '/fr/track/777' }, { left: 10, top: 960, width: 100, height: 20 })); };
      row.children = [rowBtn]; a.rowEl = row; S.trackRows = [a];
    }
  });
  vm.runInContext(fs.readFileSync(path.join(__dirname, '../page/hook.js'), 'utf8'), sandbox);
  win.__playBtn = playBtn;
  return { S, win, metadata };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let n = 0; const ok = (m) => console.log(`  ok ${++n} - ${m}`);

(async () => {
  const { S, win, metadata } = build();
  const send = (cmd) => win._l.message.forEach((f) => f({ source: win, data: { channel: '__MO_CMD__', cmd } }));
  const result = async (id) => { for (let i = 0; i < 120; i++) { const r = S.posted.filter((m) => m.payload.kind === 'result' && m.payload.id === id).pop(); if (r) return r.payload; await sleep(100); } throw new Error('pas de résultat ' + id); };
  const state = () => win.__MO_DIAG__().etat;
  const playBtnLabel = (l) => { win.__playBtn.attrs['aria-label'] = l; };

  let st = state();
  assert.strictEqual(st.title, 'Monstruo'); assert.ok(st.cover.includes('/500x500-'));
  assert.strictEqual(st.duration, 183); assert.ok(st.position >= 45 && st.position < 48, 'position lue sur la barre');
  assert.strictEqual(st.playing, true); assert.strictEqual(st.canVolume, true); assert.ok(Math.abs(st.volume - 0.5) < 1e-9);
  assert.ok(/temps=slider lecture=button\(none\/-\/pause\) volume=slider/.test(st.diag), st.diag);
  ok('sans <audio> : durée, position, volume lus sur la page ; lecture déduite du bouton « Pause » (pas « Lecture aléatoire »)');

  send({ id: 1, action: 'pause' }); let r = await result(1);
  assert.strictEqual(r.ok, true); assert.strictEqual(state().playing, false);
  const frozen = state().position; await sleep(1200); assert.ok(Math.abs(state().position - frozen) < 0.01);
  ok('pause confirmée par l\'état réel ; la position reste figée');

  assert.ok(!S.rowClicked, 'le bouton d\'une ligne de titre ne doit jamais être cliqué');
  send({ id: 2, action: 'play' }); r = await result(2); assert.strictEqual(r.ok, true); assert.strictEqual(state().playing, true); assert.ok(!S.rowClicked);
  ok('lecture confirmée');

  // Pause faite directement dans Deezer (pas par le mod) : l'état envoyé doit basculer en moins d'une seconde
  S.base = S.cur(); S.playing = false; S.t0 = Date.now(); playBtnLabel('Lecture');
  const t0 = Date.now(); let flipped = null;
  while (Date.now() - t0 < 1500) { const last = S.posted.filter((m) => m.payload.kind === 'state').pop(); if (last && last.payload.state.playing === false) { flipped = Date.now() - t0; break; } await sleep(50); }
  assert.ok(flipped !== null && flipped < 900, 'pause détectée en ' + flipped + ' ms');
  S.playing = true; S.t0 = Date.now(); playBtnLabel('Pause'); await sleep(700);
  ok('pause faite dans Deezer : état envoyé en ' + flipped + ' ms (sans attendre le cycle d\'1 s)');

  send({ id: 3, action: 'volume', value: 0.8 }); r = await result(3);
  assert.strictEqual(r.ok, true); assert.ok(Math.abs(state().volume - 0.8) < 0.02);
  ok('volume : curseur Deezer déplacé ET relu (0,8)');

  S.volumeBroken = true; send({ id: 4, action: 'volume', value: 0.2 }); r = await result(4);
  assert.strictEqual(r.ok, false); assert.strictEqual(r.error, 'volume_not_applied'); S.volumeBroken = false;
  ok('volume non appliqué par la page → échec explicite (jamais de faux succès)');

  send({ id: 5, action: 'seek', seconds: 100 }); r = await result(5);
  assert.strictEqual(r.ok, true); assert.ok(Math.abs(state().position - 100) < 4);
  ok('seek vérifié (position relue ≈ 100 s)');

  assert.ok(!S.rowClicked);
  S.playBroken = true; send({ id: 6, action: 'toggle' }); r = await result(6);
  assert.strictEqual(r.ok, false); assert.strictEqual(r.error, 'state_unchanged'); S.playBroken = false; assert.ok(!S.rowClicked, 'même en échec, aucun bouton de ligne cliqué');
  ok('bouton sans effet → « state_unchanged », pas de faux succès');

  // Sans lecteur exposé : échec explicite, AUCUNE navigation, AUCUN rechargement, AUCUN clic sur la page
  send({ id: 7, action: 'playPlaylist', playlistId: '55', trackId: '777' }); r = await result(7);
  assert.strictEqual(r.ok, false); assert.strictEqual(r.error, 'no_page_api');
  assert.strictEqual(S.history.length, 0); assert.strictEqual(S.backCalled, 0);
  ok('lecteur Deezer non exposé → « no_page_api », page intacte (pas de pushState, pas de history.back)');

  // Avec le lecteur : appel direct, index calculé depuis la playlist, résultat vérifié sur le titre réel
  const calls = [];
  win.dzPlayer = { play(arg) { calls.push(arg); metadata.title = 'Autre titre'; S.base = 0; S.t0 = Date.now(); } };
  win[Symbol.for('musicoverlay.gw')] = { getTracks: async () => [{ id: '1', title: 'A' }, { id: '2', title: 'B' }, { id: '777', title: 'Autre titre' }] };
  send({ id: 71, action: 'playPlaylist', playlistId: '55', trackId: '777' }); r = await result(71);
  assert.strictEqual(r.ok, true, JSON.stringify(r));
  assert.strictEqual(JSON.stringify(calls), JSON.stringify([{ type: 'playlist', id: '55', index: 2 }]));
  assert.strictEqual(S.history.length, 0); assert.strictEqual(S.backCalled, 0); assert.strictEqual(win.__MO_DIAG__().etat.title, 'Autre titre');
  ok('titre lancé via dzPlayer.play({playlist, index 2}) : aucune navigation, titre vérifié');

  // Lecture aléatoire d'une playlist : index tiré au hasard, titre vérifié, bouton aléatoire activé seulement s'il est explicitement inactif
  {
    const calls2 = [];
    const titles = ['A1', 'B2', 'C3', 'D4'];
    win.dzPlayer = { play(arg) { calls2.push(arg); metadata.title = titles[arg.index]; S.base = 0; S.t0 = Date.now(); } };
    win[Symbol.for('musicoverlay.gw')] = { getTracks: async () => titles.map((x, i) => ({ id: String(i + 1), title: x })) };
    send({ id: 80, action: 'playPlaylist', playlistId: '55', shuffle: true }); r = await result(80);
    assert.strictEqual(r.ok, true, JSON.stringify(r));
    assert.strictEqual(calls2.length, 1); assert.strictEqual(calls2[0].type, 'playlist');
    assert.ok(Number.isInteger(calls2[0].index) && calls2[0].index >= 0 && calls2[0].index < 4);
    assert.ok(!S.shuffleClicked, 'bouton sans aria-pressed : jamais cliqué à l\'aveugle');
    ok('playPlaylist shuffle : départ aléatoire valide, titre vérifié, bouton aléatoire non touché s\'il est ambigu');
  }

  // « Aléatoire » : le mode aléatoire de Deezer est activé par son lecteur, et jamais basculé s'il l'est déjà
  {
    const saved = win.dzPlayer, gwKey = Symbol.for('musicoverlay.gw'), set = [];
    let on = false;
    win.dzPlayer = { play(arg) { metadata.title = ['S1', 'S2'][arg.index]; S.base = 0; S.t0 = Date.now(); }, isShuffle: () => on, setShuffle: (v) => { set.push(v); on = v; } };
    win[gwKey] = { getTracks: async () => [{ id: '1', title: 'S1' }, { id: '2', title: 'S2' }] };
    send({ id: 85, action: 'playPlaylist', playlistId: '55', shuffle: true }); r = await result(85);
    assert.strictEqual(r.ok, true, JSON.stringify(r)); assert.deepStrictEqual(set, [true]);
    metadata.title = 'Z0'; await sleep(1500);
    send({ id: 86, action: 'playPlaylist', playlistId: '55', shuffle: true }); r = await result(86);
    assert.strictEqual(r.ok, true, JSON.stringify(r)); assert.deepStrictEqual(set, [true], 'déjà actif : rien à changer');
    win.dzPlayer = saved;
    ok('playPlaylist shuffle : mode aléatoire de Deezer activé par le lecteur, une seule fois');
  }

  // Bouton aléatoire de l'application : active puis coupe, et l'état est annoncé à l'application
  {
    const saved = win.dzPlayer;
    let on = false;
    win.dzPlayer = { play() {}, isShuffle: () => on, setShuffle: (v) => { on = v; } };
    send({ id: 87, action: 'shuffle', on: true }); r = await result(87);
    assert.strictEqual(r.ok, true, JSON.stringify(r)); assert.strictEqual(on, true);
    await sleep(1500);
    assert.strictEqual([...S.posted].reverse().map((m) => m.payload).find((p) => p && p.kind === 'state').state.shuffle, true);
    send({ id: 88, action: 'shuffle' }); r = await result(88);
    assert.strictEqual(r.ok, true, JSON.stringify(r)); assert.strictEqual(on, false, 'sans état voulu : inversé');
    win.dzPlayer = { play() {} };
    send({ id: 89, action: 'shuffle', on: true }); r = await result(89);
    assert.strictEqual(r.error, 'cannot_shuffle', 'état illisible : pas de clic à l\'aveugle');
    assert.ok(!S.shuffleClicked);
    win.dzPlayer = saved;
    ok('shuffle : activé, coupé, état annoncé, jamais cliqué à l\'aveugle');
  }

  // MP3 personnel (ajouté à la main dans une playlist) : id négatif, Media Session PÉRIMÉE (titre / pochette du titre précédent)
  {
    const lastState = () => [...S.posted].reverse().map((m) => m.payload).find((p) => p && p.kind === 'state').state;
    const saved = win.dzPlayer;
    win.dzPlayer = { getCurrentSong: () => ({ SNG_ID: '-1234567', SNG_TITLE: 'Feel It', ART_NAME: 'd4vd', ALB_TITLE: 'Invincible' }), play() {} };
    await sleep(1500);
    let st = lastState();
    assert.strictEqual(st.title, 'Feel It', 'le titre vient du lecteur, pas de la Media Session périmée : ' + st.title);
    assert.strictEqual(st.artist, 'd4vd'); assert.strictEqual(st.album, 'Invincible');
    assert.strictEqual(st.cover, null, 'pas la pochette du titre précédent');
    assert.strictEqual(st.url, null, 'aucun lien Deezer pour un MP3 personnel (ni /track/, ni recherche)');
    assert.strictEqual(st.upload, true);
    win.dzPlayer = { getCurrentSong: () => ({ SNG_ID: '4242', SNG_TITLE: 'Autre', ART_NAME: 'X' }), play() {} };
    await sleep(1500);
    st = lastState();
    assert.strictEqual(st.title, metadata.title, 'titre du catalogue : la Media Session reste prioritaire');
    assert.strictEqual(st.upload, false); assert.strictEqual(st.url, 'https://www.deezer.com/track/4242');
    win.dzPlayer = saved;
    ok('MP3 personnel : bon titre / artiste, ni pochette périmée ni faux lien ; titre du catalogue inchangé');
  }

  // File d'attente : lue dans dzPlayer (id réservé « 0 »), avec les champs internes de Deezer
  {
    win.dzPlayer = { getTrackList: () => [{ SNG_ID: 11, SNG_TITLE: 'Q1', ART_NAME: 'AA', ALB_TITLE: 'BB', ALB_PICTURE: 'abc', DURATION: '181' }, { SNG_ID: '12', SNG_TITLE: 'Q2', VERSION: '(Live)', ART_NAME: 'CC' }, { junk: true }], play() {} };
    const before = S.posted.length;
    send({ id: 90, action: 'getTracks', playlistId: '0' }); r = await result(90);
    assert.strictEqual(r.ok, true, JSON.stringify(r));
    const msg = (S.posted.slice(before).find((m) => m.payload.kind === 'tracks') || {}).payload;
    assert.ok(msg, 'résultat tracks posté'); assert.strictEqual(msg.playlistId, '0');
    assert.strictEqual(msg.items.length, 2, 'entrée invalide ignorée');
    assert.strictEqual(JSON.stringify(msg.items[0]), JSON.stringify({ id: '11', title: 'Q1', artist: 'AA', album: 'BB', cover: 'https://cdn-images.dzcdn.net/images/cover/abc/120x120-000000-80-0-0.jpg', duration: 181 }));
    assert.strictEqual(msg.items[1].title, 'Q2 (Live)');
    win.dzPlayer = { play() {} }; // aucune méthode de file connue
    send({ id: 91, action: 'getTracks', playlistId: '0' }); r = await result(91);
    assert.strictEqual(r.ok, false); assert.strictEqual(r.error, 'queue_unavailable');
    ok('file d\'attente : lecture via dzPlayer, normalisation, erreur claire si indisponible');
  }

  // Cliquer un titre de la liste de lecture y va sans la remplacer : jamais de play() d'un titre seul
  {
    const titles = ['File un', 'File deux', 'File trois', 'File quatre'];
    const played = [], jumps = [];
    let at = 0;
    const go = (n) => { at = n; metadata.title = titles[n]; S.base = 0; S.t0 = Date.now(); };
    const player = { getTrackList: () => titles.map((x, i) => ({ SNG_ID: 500 + i, SNG_TITLE: x })), getTrackListIndex: () => at, play: (a) => played.push(a), playTrackAtIndex: (n) => { jumps.push(n); go(n); } };
    win.dzPlayer = player;
    go(0); await sleep(1500);
    send({ id: 95, action: 'playPlaylist', playlistId: '0', trackId: '502' }); r = await result(95);
    assert.strictEqual(r.ok, true, JSON.stringify(r)); assert.deepStrictEqual(jumps, [2]);
    // sans saut direct : « suivant » jusqu'au titre voulu
    delete player.playTrackAtIndex;
    let skips = 0;
    const realClick = S.nextBtn.click;
    S.nextBtn.click = () => { skips++; go(at + 1); };
    go(1); await sleep(1500);
    send({ id: 96, action: 'playPlaylist', playlistId: '0', trackId: '503' }); r = await result(96);
    assert.strictEqual(r.ok, true, JSON.stringify(r)); assert.strictEqual(skips, 2); assert.strictEqual(at, 3);
    assert.strictEqual(played.length, 0, 'la file n\'est jamais remplacée');
    send({ id: 97, action: 'playPlaylist', playlistId: '0', trackId: '999' }); r = await result(97);
    assert.strictEqual(r.error, 'track_not_found_in_playlist');
    S.nextBtn.click = realClick;
    ok('liste de lecture : saut direct ou « suivant » répété, sans la remplacer');
  }

  // Le lecteur accepte l'appel mais rien ne change → échec explicite
  // Le titre attendu est « A1 » (piste 1 de la liste du test précédent) : le test précédent tire un titre AU HASARD, qui pouvait déjà
  // être « A1 » (1 fois sur 4) → lancement « réussi » à raison. On met donc un autre titre avant.
  metadata.title = 'Z9'; await sleep(1500);
  win.dzPlayer = { play() {} };
  send({ id: 72, action: 'playPlaylist', playlistId: '55', trackId: '1' }); r = await result(72);
  assert.strictEqual(r.ok, false); assert.strictEqual(r.error, 'player_api_failed');
  ok('appel sans effet réel → « player_api_failed » (pas de faux succès)');

  // Titre absent de la playlist
  send({ id: 73, action: 'playPlaylist', playlistId: '55', trackId: '999' }); r = await result(73);
  assert.strictEqual(r.error, 'track_not_found_in_playlist');
  ok('titre absent de la playlist → erreur explicite, lecteur non appelé');

  // Deux ordres simultanés : le second est refusé (pas d'enchaînement incontrôlé)
  win.dzPlayer = { play() { metadata.title = 'Lent'; } };
  send({ id: 74, action: 'playTrack', trackId: '5' }); send({ id: 75, action: 'playTrack', trackId: '6' });
  const r74 = await result(74), r75 = await result(75);
  assert.ok(r74.ok === true || r74.error === 'player_api_failed'); assert.ok(r75.ok === true || r75.error === 'player_api_failed' || r75.error === 'busy');
  ok('ordres successifs sérialisés');

  // Lecture sans coupure : l'élément média CUMULE les titres (480 s, position 375 s) alors que le titre courant dure 184 s
  S.audio = [{ tagName: 'AUDIO', duration: 480, currentTime: 375, paused: false, ended: false, volume: 1 }];
  win.navigator.mediaSession.setPositionState({ duration: 184, position: 120, playbackRate: 1 });
  await sleep(150); st = state();
  assert.strictEqual(st.duration, 184); assert.ok(Math.abs(st.position - 120) < 2, 'position ' + st.position);
  assert.ok(/temps=session/.test(st.diag), st.diag);
  ok('élément média cumulant plusieurs titres : durée et position du titre COURANT (Media Session), pas la somme');
  S.audio = [];

  // Lecteur interne de Deezer : temps et volume par titre ; le volume écrit est relu
  let dzVol = 0.3;
  win.dzPlayer = { getDuration: () => 200, getPosition: () => 50, getVolume: () => dzVol, setVolume: (v) => { dzVol = v; } };
  st = state(); assert.strictEqual(st.duration, 200); assert.strictEqual(st.position, 50); assert.ok(Math.abs(st.volume - 0.3) < 1e-9);
  assert.ok(/temps=dz/.test(st.diag) && /volume=dz/.test(st.diag), st.diag);
  send({ id: 81, action: 'volume', value: 0.7 }); r = await result(81);
  assert.strictEqual(r.ok, true); assert.ok(Math.abs(state().volume - 0.7) < 1e-9);
  win.dzPlayer.setVolume = () => {}; // le lecteur ignore l'ordre ET aucun curseur de repli ne bouge
  S.volumeBroken = true; send({ id: 82, action: 'volume', value: 0.1 }); r = await result(82); S.volumeBroken = false;
  assert.strictEqual(r.ok, false); assert.strictEqual(r.error, 'volume_not_applied');
  ok('volume lu et écrit via le lecteur Deezer, relu après écriture ; ordre ignoré → échec explicite');
  delete win.dzPlayer;

  send({ id: 8, action: 'next' }); r = await result(8);
  assert.strictEqual(r.ok, false); // le faux lecteur ne change pas de titre → vérification échoue
  ok('« suivant » sans changement réel de titre → échec explicite');


  // Lecture / pause avec une Media Session ET un libellé de bouton périmés : UNE seule action (avant : un 2e clic 3 s plus tard
  // inversait la lecture), et des clics répétés ne s'empilent pas.
  {
    const T = build();
    const tsend = (cmd) => T.win._l.message.forEach((f) => f({ source: T.win, data: { channel: '__MO_CMD__', cmd } }));
    const tres = async (id) => { for (let i = 0; i < 150; i++) { const r = T.S.posted.filter((m) => m.payload.kind === 'result' && m.payload.id === id).pop(); if (r) return r.payload; await sleep(100); } return null; };
    const a = { tagName: 'AUDIO', duration: 200, currentTime: 10, paused: true, ended: false, volume: 1 };
    T.S.audio = [a]; T.win.__playBtn.attrs['aria-label'] = 'Lecture';
    let clicks = 0; T.win.__playBtn.click = () => { clicks++; a.paused = !a.paused; };
    T.win.navigator.mediaSession.playbackState = 'paused'; // périmée : ne bougera plus
    tsend({ id: 1, action: 'play' }); let r = await tres(1);
    assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(clicks, 1, 'un seul clic'); assert.strictEqual(a.paused, false);
    await sleep(2200); assert.strictEqual(clicks, 1, 'aucun second clic tardif'); assert.strictEqual(a.paused, false, 'la lecture n\'est pas repassée en pause');
    ok('lecture avec session et bouton périmés : un seul clic, pas de retour en pause 3 s plus tard');
    tsend({ id: 2, action: 'pause' }); r = await tres(2);
    assert.ok(r && r.ok, JSON.stringify(r)); assert.strictEqual(a.paused, true);
    ok('pause avec session périmée : appliquée sur le vrai lecteur et confirmée');
    // clics répétés : seul le dernier ordre explicite compte
    clicks = 0; const slow = T.win.__playBtn.click; T.win.__playBtn.click = () => { clicks++; }; // bouton sans effet : la 1re commande dure
    a.paused = true; a.playBroken = true;
    tsend({ id: 11, action: 'play' }); tsend({ id: 12, action: 'pause' }); tsend({ id: 13, action: 'play' });
    const r12 = await tres(12); assert.ok(r12 && r12.ok, 'ordre remplacé : réponse immédiate');
    T.win.__playBtn.click = slow;
    const r13 = await tres(13); assert.ok(r13, 'dernier ordre traité');
    assert.strictEqual(a.paused, false, 'état final = dernier ordre (lecture)');
    ok('clics répétés pendant une commande en cours : les ordres intermédiaires sont remplacés, état final = dernier ordre');
  }

  console.log(`\nhook.js : ${n} groupes de tests OK`); process.exit(0);
})().catch((e) => { console.error('ÉCHEC', e); process.exit(1); });
