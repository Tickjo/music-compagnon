// Test de la sélection par plateforme de background.js (faux chrome / faux WebSocket) : node tests/background.test.js
'use strict';
const vm = require('vm'), fs = require('fs'), path = require('path'), assert = require('assert');
const sent = [], sockets = [], toTabs = [], created = [], updated = []; let queried = []; let onMsg, onRemoved, onFocus, onActivated; let fg = null;
class WS { constructor() { this.readyState = 0; sockets.push(this); setTimeout(() => { this.readyState = 1; this.onopen && this.onopen(); }, 0); } send(d) { sent.push(JSON.parse(d)); } close() {} }
WS.OPEN = 1; WS.CONNECTING = 0;
const chrome = {
  storage: { local: { get: async () => ({ token: 't', port: 47653 }) }, onChanged: { addListener() {} } },
  alarms: { create() {}, onAlarm: { addListener() {} } },
  runtime: { onMessage: { addListener: (f) => { onMsg = f; } }, onStartup: { addListener() {} }, onInstalled: { addListener() {} }, getManifest: () => ({ version: '1.9.0' }) },
  windows: { update: async () => {}, getLastFocused: async () => ({ state: 'normal', tabs: fg === null ? [] : [{ id: fg, active: true }, { id: 999, active: false }] }), onFocusChanged: { addListener: (f) => { onFocus = f; } } },
  tabs: { onActivated: { addListener: (f) => { onActivated = f; } }, onRemoved: { addListener: (f) => { onRemoved = f; } }, sendMessage: async (id, m) => { toTabs.push([id, m]); }, query: async () => queried, update: async (id, o) => { updated.push([id, o]); return { id, windowId: 1 }; }, reload: async () => {}, create: async (o) => { created.push(o); } },
};
const sb = { chrome, WebSocket: WS, setTimeout, clearTimeout, console, JSON, Date, Map, Math, Number, URL };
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
  // Même demande reçue plusieurs fois (relances de l'application pendant le chargement) : UN seul onglet ouvert
  {
    const n = created.length;
    sb.__t.onBridgeMessage({ type: 'cmd', id: 50, action: 'openTrack', provider: 'youtube', trackId: 'abcdefghijk', seconds: 0 });
    sb.__t.onBridgeMessage({ type: 'cmd', id: 51, action: 'openTrack', provider: 'youtube', trackId: 'abcdefghijk', seconds: 3 });
    await sleep(2800);
    assert.strictEqual(created.length, n + 1, 'une seule ouverture pour deux demandes identiques');
    assert.strictEqual(sent.filter((m) => m.type === 'result' && (m.id === 50 || m.id === 51) && m.ok).length, 2, 'les deux demandes reçoivent une réponse');
    console.log('  ok 9c - demande d\'ouverture répétée : un seul onglet');
  }
  // Un onglet YouTube déjà connu (accueil, par exemple) reçoit la commande : aucun nouvel onglet
  {
    const n = created.length;
    page(80, { provider: 'youtube', title: null, playing: false });
    sb.__t.onBridgeMessage({ type: 'cmd', id: 52, action: 'openTrack', provider: 'youtube', trackId: 'bcdefghijkl', seconds: 5 });
    await sleep(100);
    assert.strictEqual(created.length, n, 'pas de nouvel onglet : l\'onglet connu reçoit la commande');
    assert.strictEqual(toTabs.at(-1)[0], 80);
    assert.strictEqual(toTabs.at(-1)[1].cmd.action, 'openTrack');
    onRemoved(80);
    console.log('  ok 9d - onglet YouTube connu : la commande lui est envoyée, rien n\'est créé');
  }
  // Suivi de l'écoute en groupe pour le menu de l'extension
  {
    sb.__t.onBridgeMessage({ type: 'party', active: true, status: 'connected', code: 'ABCD-EFGH', count: 2, max: 8, mode: 'all', members: [] });
    let st = null; onMsg({ type: 'getStatus' }, {}, (r) => { st = r; });
    await sleep(20);
    assert.strictEqual(st.party.count, 2); assert.strictEqual(st.party.mode, 'all');
    sb.__t.onBridgeMessage({ type: 'party', active: false });
    st = null; onMsg({ type: 'getStatus' }, {}, (r) => { st = r; });
    await sleep(20);
    assert.strictEqual(st.party, null);
    console.log('  ok 9e - suivi de session transmis au menu, effacé en fin de session');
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
  // Menu : informations par plateforme, dernière commande, actions cliquables
  {
    for (let i = 1; i < 90; i++) onRemoved(i);
    page(90, { provider: 'youtube', title: 'Clip', artist: 'Chaîne', playing: true, position: 12, duration: 100, volume: 0.4, hook: '1.14.0' });
    sb.__t.onBridgeMessage({ type: 'cmd', id: 70, action: 'pause', provider: 'youtube' });
    onMsg({ type: 'page', payload: { kind: 'result', id: 70, ok: true } }, { tab: { id: 90 } });
    let st = null; onMsg({ type: 'getStatus' }, {}, (r) => { st = r; });
    await sleep(20);
    const yt = st.platforms.find((p) => p.id === 'youtube');
    assert.strictEqual(yt.tabs, 1); assert.strictEqual(yt.title, 'Clip'); assert.strictEqual(yt.duration, 100); assert.strictEqual(yt.volume, 0.4);
    assert.strictEqual(st.lastCmd.action, 'pause'); assert.strictEqual(st.lastCmd.ok, true);
    let r = null; onMsg({ type: 'focusTab', provider: 'youtube' }, {}, (x) => { r = x; });
    await sleep(20);
    assert.strictEqual(r.ok, true); assert.strictEqual(JSON.stringify(updated.at(-1)), JSON.stringify([90, { active: true }]));
    r = null; onMsg({ type: 'openSite', provider: 'youtube' }, {}, (x) => { r = x; });
    await sleep(20);
    assert.strictEqual(created.at(-1).url, 'https://www.youtube.com/');
    onRemoved(90);
    console.log('  ok 11 - menu : infos par plateforme, dernière commande, aller à l\'onglet / ouvrir le site');
  }
  console.log('\nbackground.js : 14 groupes OK'); process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
