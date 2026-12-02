// Music Overlay — bridge local
// Relie l'extension Brave (Deezer Web) au mod Minecraft via WebSocket, sur 127.0.0.1 uniquement.
//
//   extension Brave  ──ws──►  bridge  ◄──ws──  mod Minecraft
//
// Sécurité :
//  - écoute uniquement sur 127.0.0.1 ;
//  - refuse toute connexion dont l'en-tête Origin n'est pas celui d'une extension (un site web
//    ne peut donc pas parler au bridge, même en visant localhost) ;
//  - jeton secret obligatoire dans le premier message (comparaison à temps constant) ;
//  - seules les actions de la liste blanche ci-dessous sont relayées, avec validation des paramètres ;
//  - le jeton n'est jamais écrit dans les logs.

'use strict';

const fs = require('fs');
const os = require('os');
const path = require('path');
const crypto = require('crypto');
const { WebSocketServer } = require('ws');

const DEFAULT_PORT = 47653;
const HELLO_TIMEOUT_MS = 5000;
const PING_INTERVAL_MS = 20000;
const MAX_PAYLOAD = 4 * 1024 * 1024;

const ID_RE = /^[0-9]{1,20}$/;
const isNum = (v) => typeof v === 'number' && Number.isFinite(v);

// Actions que le mod a le droit de demander à l'extension, avec validation des paramètres.
const COMMANDS = {
  play: () => true,
  pause: () => true,
  toggle: () => true,
  next: () => true,
  prev: () => true,
  seek: (m) => isNum(m.seconds) && m.seconds >= 0 && m.seconds < 86400,
  volume: (m) => isNum(m.value) && m.value >= 0 && m.value <= 1,
  playTrack: (m) => typeof m.trackId === 'string' && ID_RE.test(m.trackId),
  playPlaylist: (m) =>
    typeof m.playlistId === 'string' && ID_RE.test(m.playlistId) &&
    (m.trackId === undefined || (typeof m.trackId === 'string' && ID_RE.test(m.trackId))),
  getPlaylists: () => true,
  getTracks: (m) => typeof m.playlistId === 'string' && ID_RE.test(m.playlistId),
};

// Types de messages que l'extension peut envoyer au mod.
const EXT_TO_MOD = new Set(['state', 'playlists', 'tracks', 'result']);

function configDir() {
  return process.env.MUSIC_OVERLAY_HOME || path.join(os.homedir(), '.music-overlay');
}

function loadConfig() {
  const dir = configDir();
  const file = path.join(dir, 'bridge.json');
  let cfg = {};
  try { cfg = JSON.parse(fs.readFileSync(file, 'utf8')); } catch (e) { /* premier lancement */ }
  let dirty = false;
  if (!Number.isInteger(cfg.port) || cfg.port < 1024 || cfg.port > 65535) { cfg.port = DEFAULT_PORT; dirty = true; }
  if (typeof cfg.token !== 'string' || cfg.token.length < 24) { cfg.token = crypto.randomBytes(24).toString('hex'); dirty = true; }
  if (dirty) {
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(file, JSON.stringify(cfg, null, 2));
    try { fs.chmodSync(file, 0o600); } catch (e) { /* Windows */ }
  }
  return { cfg, file };
}

function safeEqual(a, b) {
  if (typeof a !== 'string' || typeof b !== 'string') return false;
  const ba = Buffer.from(a), bb = Buffer.from(b);
  return ba.length === bb.length && crypto.timingSafeEqual(ba, bb);
}

function createBridge({ port, token, host = '127.0.0.1', log = () => {} }) {
  const mods = new Set();
  const exts = new Set();
  let lastState = null;

  const send = (ws, obj) => { if (ws.readyState === 1) ws.send(JSON.stringify(obj)); };
  const statusMsg = () => ({ type: 'status', extension: exts.size > 0 });
  const broadcastStatus = () => { for (const m of mods) send(m, statusMsg()); };

  const wss = new WebSocketServer({
    host, port, maxPayload: MAX_PAYLOAD,
    verifyClient: ({ origin }) => {
      // Le mod Java n'envoie pas d'Origin ; l'extension envoie chrome-extension://…
      if (!origin) return true;
      return origin.startsWith('chrome-extension://');
    },
  });

  wss.on('connection', (ws) => {
    let role = null;
    ws.isAlive = true;
    ws.on('pong', () => { ws.isAlive = true; });

    const helloTimer = setTimeout(() => { if (!role) ws.close(4401, 'hello timeout'); }, HELLO_TIMEOUT_MS);

    ws.on('message', (data) => {
      let msg;
      try { msg = JSON.parse(data.toString()); } catch (e) { return; }
      if (!msg || typeof msg !== 'object') return;

      if (!role) {
        if (msg.type !== 'hello' || !safeEqual(msg.token, token) || (msg.role !== 'mod' && msg.role !== 'extension')) {
          log('connexion refusée (hello invalide)');
          return ws.close(4403, 'unauthorized');
        }
        clearTimeout(helloTimer);
        role = msg.role;
        if (role === 'mod') {
          mods.add(ws);
          send(ws, statusMsg());
          if (lastState) send(ws, { type: 'state', state: lastState });
        } else {
          exts.add(ws);
          broadcastStatus();
        }
        log(`${role} connecté`);
        return;
      }

      if (role === 'extension') {
        if (!EXT_TO_MOD.has(msg.type)) return;
        if (msg.type === 'state') lastState = msg.state;
        for (const m of mods) send(m, msg);
      } else {
        if (msg.type !== 'cmd') return;
        const validate = COMMANDS[msg.action];
        if (!Object.prototype.hasOwnProperty.call(COMMANDS, msg.action) || !validate(msg)) {
          return send(ws, { type: 'result', id: msg.id, ok: false, error: 'invalid_command' });
        }
        if (exts.size === 0) {
          return send(ws, { type: 'result', id: msg.id, ok: false, error: 'extension_offline' });
        }
        for (const e of exts) send(e, msg);
      }
    });

    ws.on('close', () => {
      clearTimeout(helloTimer);
      if (role === 'mod') mods.delete(ws);
      if (role === 'extension') {
        exts.delete(ws);
        if (exts.size === 0) {
          lastState = null;
          for (const m of mods) send(m, { type: 'state', state: null });
        }
        broadcastStatus();
      }
      if (role) log(`${role} déconnecté`);
    });
    ws.on('error', () => { /* évite tout crash sur une socket cassée */ });
  });

  const pinger = setInterval(() => {
    for (const ws of wss.clients) {
      if (!ws.isAlive) { ws.terminate(); continue; }
      ws.isAlive = false;
      try { ws.ping(); } catch (e) { /* ignore */ }
    }
  }, PING_INTERVAL_MS);

  return {
    wss,
    close: () => new Promise((resolve) => {
      clearInterval(pinger);
      for (const ws of wss.clients) ws.terminate();
      wss.close(() => resolve());
    }),
    stats: () => ({ mods: mods.size, extensions: exts.size }),
  };
}

if (require.main === module) {
  const { cfg, file } = loadConfig();
  const stamp = () => new Date().toLocaleTimeString('fr-FR');
  const bridge = createBridge({ port: cfg.port, token: cfg.token, log: (m) => console.log(`[${stamp()}] ${m}`) });
  bridge.wss.on('listening', () => {
    console.log('Music Overlay — bridge démarré');
    console.log(`  Adresse : ws://127.0.0.1:${cfg.port}  (local uniquement)`);
    console.log(`  Config  : ${file}`);
    console.log('  Jeton   : à copier dans le popup de l\'extension (voir README).');
    console.log('            Le mod le lit automatiquement dans ce fichier.');
    if (process.argv.includes('--show-token')) console.log(`  Jeton   : ${cfg.token}`);
    else console.log('            (lance avec --show-token pour l\'afficher)');
  });
  bridge.wss.on('error', (err) => {
    if (err.code === 'EADDRINUSE') console.error(`Le port ${cfg.port} est déjà utilisé (bridge déjà lancé ?).`);
    else console.error('Erreur du bridge :', err.message);
    process.exit(1);
  });
  process.on('SIGINT', () => bridge.close().then(() => process.exit(0)));
}

module.exports = { createBridge, loadConfig, COMMANDS };
