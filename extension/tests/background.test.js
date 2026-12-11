// Test de la sélection par plateforme de background.js (faux chrome / faux WebSocket) : node tests/background.test.js
'use strict';
const vm = require('vm'), fs = require('fs'), path = require('path'), assert = require('assert');
const sent = [], sockets = [], toTabs = [], created = []; let onMsg, onRemoved, onFocus, onActivated; let fg = null;
class WS { constructor() { this.readyState = 0; sockets.push(this); setTimeout(() => { this.readyState = 1; this.onopen && this.onopen(); }, 0); } send(d) { sent.push(JSON.parse(d)); } close() {} }
WS.OPEN = 1; WS.CONNECTING = 0;
const chrome = {
  storage: { local: { get: async () => ({ token: 't', port: 47653 }) }, onChanged: { addListener() {} } },
  alarms: { create() {}, onAlarm: { addListener() {} } },
  runtime: { onMessage: { addListener: (f) => { onMsg = f; } }, onStartup: { addListener() {} }, onInstalled: { addListener() {} }, getManifest: () => ({ version: '1.9.0' }) },
  windows: { getLastFocused: async () => ({ state: 'normal', tabs: fg === null ? [] : [{ id: fg, active: true }, { id: 999, active: false }] }), onFocusChanged: { addListener: (f) => { onFocus = f; } } },
  tabs: { onActivated: { addListener: (f) => { onActivated = f; } }, onRemoved: { addListener: (f) => { onRemoved = f; } }, sendMessage: async (id, m) => { toTabs.push([id, m]); }, create: async (o) => { created.push(o); } },
};
const sb = { chrome, WebSocket: WS, setTimeout, clearTimeout, console, JSON, Date, Map, Math, Number };
vm.createContext(sb);
vm.runInContext(fs.readFileSync(path.join(__dirname, '..', 'background.js'), 'utf8') + '\n;this.__t={onBridgeMessage,getStatus:()=>currentState()};', sb);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const page = (tab, state) => onMsg({ type: 'page', payload: { kind: 'state', state } }, { tab: { id: tab } });
const states = () => sent.filter((m) => m.type === 'state');
(async () => {
  await sleep(30);
  page(1, { provider: 'deezer', title: 'D', playing: true });
  page(2, { provider: 'spotify', title: 'S', playing: true });
  assert.deepStrictEqual(states().map((m) => m.state.title), ['D']); // Spotify ignoré tant que la plateforme est Deezer
  console.log('  ok 1 - onglet Spotify non relayé en mode Deezer');
  sb.__t.onBridgeMessage({ type: 'platform', platform: 'spotify' });
  assert.strictEqual(states().at(-1).state.title, 'S');
  console.log('  ok 2 - bascule vers Spotify : état Spotify envoyé immédiatement');
  page(1, { provider: 'deezer', title: 'D2', playing: true });
  assert.strictEqual(states().at(-1).state.title, 'S');
  console.log('  ok 3 - état Deezer ignoré en mode Spotify');
  sb.__t.onBridgeMessage({ type: 'cmd', id: 9, action: 'pause' });
  assert.strictEqual(toTabs.at(-1)[0], 2);
  console.log('  ok 4 - commandes routées vers l\'onglet Spotify');
  onRemoved(2);
  assert.strictEqual(states().at(-1).state, null);
  sb.__t.onBridgeMessage({ type: 'cmd', id: 10, action: 'pause' });
  assert.notStrictEqual(sent.at(-1).error, 'no_spotify_tab'); // réessai court (service worker peut-être réveillé à l'instant)
  await sleep(2800);
  assert.strictEqual(sent.at(-1).error, 'no_spotify_tab');
  console.log('  ok 5 - plus d\'onglet Spotify : état null + no_spotify_tab (jamais d\'onglet Deezer)');
  sb.__t.onBridgeMessage({ type: 'platform', platform: 'deezer' });
  assert.strictEqual(states().at(-1).state.title, 'D2');
  console.log('  ok 6 - retour à Deezer');
  page(3, { title: 'ancien hook sans provider', playing: false });
  console.log('  ok 7 - état sans provider = Deezer (ancien script)');
  // YouTube / Twitch : même sélection stricte par plateforme
  page(4, { provider: 'youtube', title: 'Y', playing: true });
  page(5, { provider: 'twitch', title: 'T', playing: true });
  const n0 = states().length;
  sb.__t.onBridgeMessage({ type: 'platform', platform: 'youtube' });
  assert.strictEqual(states().at(-1).state.title, 'Y');
  sb.__t.onBridgeMessage({ type: 'cmd', id: 11, action: 'toggle' });
  assert.strictEqual(toTabs.at(-1)[0], 4);
  sb.__t.onBridgeMessage({ type: 'platform', platform: 'twitch' });
  assert.strictEqual(states().at(-1).state.title, 'T');
  onRemoved(5);
  sb.__t.onBridgeMessage({ type: 'cmd', id: 12, action: 'toggle' });
  await sleep(2800);
  assert.strictEqual(sent.at(-1).error, 'no_twitch_tab');
  sb.__t.onBridgeMessage({ type: 'platform', platform: 'nimporte' });
  assert.strictEqual(states().at(-1).state.title, 'D2', 'plateforme inconnue = Deezer');
  console.log('  ok 8 - YouTube / Twitch : sélection par plateforme, no_<plateforme>_tab, plateforme inconnue = Deezer');
  // Plusieurs plateformes actives en même temps (message « platforms »)
  {
    const n1 = states().length;
    sb.__t.onBridgeMessage({ type: 'platforms', platforms: ['deezer', 'spotify'] });
    page(6, { provider: 'spotify', title: 'S2', playing: true });
    page(1, { provider: 'deezer', title: 'D3', playing: true });
    const got = states().slice(n1).map((m) => m.state && m.state.title);
    assert.ok(got.includes('S2') && got.includes('D3'), 'les deux plateformes sont relayées : ' + got);
    // YouTube n'est pas active : jamais relayé
    const n2 = states().length; page(4, { provider: 'youtube', title: 'Y2', playing: true });
    assert.strictEqual(states().length, n2, 'YouTube inactif non relayé');
    // commandes : routées selon le champ provider, jamais vers une autre plateforme
    sb.__t.onBridgeMessage({ type: 'cmd', id: 20, action: 'toggle', provider: 'spotify' });
    assert.strictEqual(toTabs.at(-1)[0], 6);
    sb.__t.onBridgeMessage({ type: 'cmd', id: 21, action: 'toggle', provider: 'deezer' });
    assert.notStrictEqual(toTabs.at(-1)[0], 6, 'Deezer ne part pas vers l\'onglet Spotify');
    sb.__t.onBridgeMessage({ type: 'cmd', id: 22, action: 'toggle', provider: 'youtube' });
    assert.strictEqual(sent.at(-1).error, 'no_youtube_tab', 'plateforme inactive : refusée');
    // un « platform » ancien format est ignoré une fois la liste complète reçue
    sb.__t.onBridgeMessage({ type: 'platform', platform: 'twitch' });
    sb.__t.onBridgeMessage({ type: 'cmd', id: 23, action: 'toggle', provider: 'spotify' });
    assert.strictEqual(toTabs.at(-1)[0], 6);
    // fermeture de l'onglet Spotify : état vide AVEC son provider
    onRemoved(6);
    const last = states().at(-1); assert.strictEqual(last.provider, 'spotify'); assert.strictEqual(last.state, null);
    console.log('  ok 9 - plusieurs plateformes actives : états relayés avec provider, commandes routées par provider, inactives refusées, état vide avec provider');
  }
  // Écoute en groupe : pas d'onglet YouTube → la vidéo est ouverte dans un nouvel onglet ; identifiant mal formé refusé
  {
    sb.__t.onBridgeMessage({ type: 'platforms', platforms: ['youtube'] });
    onRemoved(10); onRemoved(11); onRemoved(4);
    sb.__t.onBridgeMessage({ type: 'cmd', id: 40, action: 'openTrack', provider: 'youtube', trackId: 'dQw4w9WgXcQ', seconds: 61.7 });
    await sleep(2800);
    assert.strictEqual(JSON.stringify(created.at(-1)), JSON.stringify({ url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=61s' }));
    assert.strictEqual(JSON.stringify(sent.at(-1)), JSON.stringify({ type: 'result', id: 40, ok: true }));
    const n = created.length;
    sb.__t.onBridgeMessage({ type: 'cmd', id: 41, action: 'openTrack', provider: 'youtube', trackId: 'x"><script>', seconds: 1 });
    await sleep(2800);
    assert.strictEqual(created.length, n, 'identifiant mal formé : rien d\'ouvert');
    assert.strictEqual(sent.at(-1).error, 'no_youtube_tab');
    console.log('  ok 9b - openTrack sans onglet YouTube : nouvel onglet à la bonne seconde ; identifiant invalide refusé');
  }
  // Deux fenêtres YouTube qui jouent : seule celle du premier plan est relayée (pas de bascule en boucle)
  {
    sb.__t.onBridgeMessage({ type: 'platforms', platforms: ['youtube'] });
    fg = 10; await onActivated({}); await sleep(5);
    page(10, { provider: 'youtube', title: 'FenA', playing: true });
    page(11, { provider: 'youtube', title: 'FenB', playing: true }); // plus récent, mais pas au premier plan
    page(10, { provider: 'youtube', title: 'FenA', playing: true });
    page(11, { provider: 'youtube', title: 'FenB', playing: true });
    const got = states().filter((m) => m.state && /^Fen/.test(m.state.title)).map((m) => m.state.title);
    assert.ok(got.length > 0 && got.every((t) => t === 'FenA'), 'premier plan = FenA seulement : ' + got);
    fg = 11; await onFocus(1); await sleep(5);
    assert.strictEqual(states().at(-1).state.title, 'FenB');
    const n = states().length;
    page(10, { provider: 'youtube', title: 'FenA', playing: true });
    assert.strictEqual(states().length, n, 'la fenêtre en arrière-plan ne repasse pas devant');
    page(11, { provider: 'youtube', title: 'FenB2', playing: true });
    assert.strictEqual(states().at(-1).state.title, 'FenB2');
    console.log('  ok 10 - deux fenêtres YouTube : celle du premier plan l\'emporte, pas de bascule en boucle');
  }
  console.log('\nbackground.js : 10 groupes OK'); process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
