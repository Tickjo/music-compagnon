// Tests du bridge : node test.js
'use strict';
const assert = require('assert');
const WebSocket = require('ws');
const { createBridge } = require('./server');

const PORT = 47999;
const TOKEN = 'x'.repeat(32);
const URL = `ws://127.0.0.1:${PORT}`;

function client(role, { token = TOKEN, origin } = {}) {
  const ws = new WebSocket(URL, origin ? { origin } : undefined);
  const inbox = [];
  const waiters = [];
  ws.on('message', (d) => {
    const m = JSON.parse(d.toString());
    const i = waiters.findIndex(w => w.pred(m));
    if (i >= 0) waiters.splice(i, 1)[0].resolve(m); else inbox.push(m);
  });
  ws.next = (pred = () => true, ms = 1500) => new Promise((resolve, reject) => {
    const i = inbox.findIndex(pred);
    if (i >= 0) return resolve(inbox.splice(i, 1)[0]);
    const w = { pred, resolve };
    waiters.push(w);
    setTimeout(() => { const k = waiters.indexOf(w); if (k >= 0) { waiters.splice(k, 1); reject(new Error('timeout')); } }, ms);
  });
  ws.silent = (pred, ms = 300) => new Promise((resolve, reject) => {
    setTimeout(() => (inbox.some(pred) ? reject(new Error('message inattendu')) : resolve()), ms);
  });
  ws.ready = new Promise((resolve, reject) => {
    ws.on('open', () => { ws.send(JSON.stringify({ type: 'hello', role, token })); resolve(); });
    ws.on('error', reject);
  });
  return ws;
}

(async () => {
  const bridge = createBridge({ port: PORT, token: TOKEN });
  await new Promise(r => bridge.wss.on('listening', r));
  let n = 0;
  const ok = (name) => console.log(`  ok ${++n} - ${name}`);

  // 1. mod valide, extension absente
  const mod = client('mod'); await mod.ready;
  assert.strictEqual((await mod.next(m => m.type === 'status')).extension, false); ok('mod connecté, statut extension=false');

  // 2. commande sans extension
  mod.send(JSON.stringify({ type: 'cmd', id: 1, action: 'next' }));
  const off = await mod.next(m => m.type === 'result');
  assert.strictEqual(off.error, 'extension_offline'); ok('commande sans extension → extension_offline');

  // 3. extension se connecte, état relayé
  const ext = client('extension', { origin: 'chrome-extension://abcdef' }); await ext.ready;
  assert.strictEqual((await mod.next(m => m.type === 'status' && m.extension)).extension, true); ok('statut extension=true');
  ext.send(JSON.stringify({ type: 'state', state: { title: 'T', artist: 'A', playing: true } }));
  assert.strictEqual((await mod.next(m => m.type === 'state')).state.title, 'T'); ok('état relayé extension → mod');

  // 4. nouveau mod reçoit l'état en cache
  const mod2 = client('mod'); await mod2.ready;
  assert.strictEqual((await mod2.next(m => m.type === 'state')).state.artist, 'A'); ok('état en cache rejoué au nouveau mod');

  // 5. commande valide relayée
  mod.send(JSON.stringify({ type: 'cmd', id: 7, action: 'seek', seconds: 42 }));
  const c = await ext.next(m => m.type === 'cmd');
  assert.strictEqual(c.action, 'seek'); assert.strictEqual(c.seconds, 42); ok('commande seek relayée mod → extension');

  // 6. commandes invalides jamais relayées
  const bad = [
    { action: 'eval', code: '1' }, { action: 'seek', seconds: -1 }, { action: 'volume', value: 5 },
    { action: 'playTrack', trackId: '../x' }, { action: 'playPlaylist', playlistId: '1', trackId: 'a' },
    { action: '__proto__' }, { action: 'toString' }, { action: 'getTracks' },
  ];
  for (const b of bad) {
    mod.send(JSON.stringify({ type: 'cmd', id: 9, ...b }));
    assert.strictEqual((await mod.next(m => m.type === 'result')).error, 'invalid_command');
  }
  await ext.silent(m => m.type === 'cmd'); ok('commandes hors liste blanche / invalides rejetées');

  // 7. l'extension ne peut pas injecter un type non autorisé
  ext.send(JSON.stringify({ type: 'cmd', action: 'next' }));
  ext.send(JSON.stringify({ type: 'hello', role: 'mod', token: TOKEN }));
  await mod.silent(m => m.type === 'cmd'); ok('types non autorisés venant de l\'extension ignorés');

  // 8. mauvais jeton
  const badTok = client('mod', { token: 'nope' });
  const code = await new Promise(r => badTok.on('close', r)); assert.strictEqual(code, 4403); ok('mauvais jeton → fermeture 4403');

  // 9. Origin d'un site web refusée
  const evil = client('mod', { origin: 'https://evil.example' });
  evil.ready.catch(() => {});
  await new Promise(r => { evil.on('error', r); evil.on('close', r); }); assert.notStrictEqual(evil.readyState, WebSocket.OPEN); ok('Origin site web refusée');

  // 10. déconnexion extension
  ext.close();
  assert.strictEqual((await mod.next(m => m.type === 'state')).state, null);
  assert.strictEqual((await mod.next(m => m.type === 'status')).extension, false); ok('déconnexion extension → état null + statut false');

  await bridge.close();
  console.log(`\n${n} groupes de tests OK`);
  process.exit(0);
})().catch((e) => { console.error('ÉCHEC :', e); process.exit(1); });
