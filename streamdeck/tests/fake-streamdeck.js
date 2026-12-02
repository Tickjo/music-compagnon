'use strict';
// Faux logiciel Stream Deck pour tester le VRAI plugin (bin/plugin.js) : serveur WebSocket + protocole d'enregistrement.
// Pilotage par stdin ("press <action>"), sortie : une ligne JSON par événement reçu du plugin.
const { spawn } = require('child_process');
const path = require('path');
const readline = require('readline');
const WebSocket = require(path.join(__dirname, '..', 'com.musiccompagnon.deck.sdPlugin', 'node_modules', 'ws'));

const PREFIX = 'com.musiccompagnon.deck.';
const KINDS = ['playpause', 'next', 'previous', 'volup', 'voldown', 'nowplaying', 'feat-overlay', 'feat-discord', 'platform', 'overlayopt', 'overlaysize', 'overlayopacity', 'overlaystyle', 'overlaymove', 'playlists'];
const settings = {}; // réglages de chaque touche (inspecteur) : « settings <kind> <json> »
const ctxOf = (k) => 'ctx-' + k;
const out = (o) => process.stdout.write(JSON.stringify(o) + '\n');

const wss = new WebSocket.Server({ port: 0, host: '127.0.0.1' }, () => {
  const port = wss.address().port;
  const plugin = spawn(process.execPath, [path.join(__dirname, '..', 'com.musiccompagnon.deck.sdPlugin', 'bin', 'plugin.js'),
    '-port', String(port), '-pluginUUID', 'UUID-TEST', '-registerEvent', 'registerPlugin', '-info', '{}'], { stdio: ['ignore', 'inherit', 'inherit'] });
  process.on('exit', () => plugin.kill());
  wss.on('connection', (ws) => {
    ws.on('message', (d) => {
      const m = JSON.parse(String(d));
      if (m.event === 'registerPlugin') {
        out({ ev: 'registered', uuid: m.uuid });
        for (const k of KINDS) ws.send(JSON.stringify({ event: 'willAppear', action: PREFIX + k, context: ctxOf(k), device: 'dev', payload: { settings: {}, controller: 'Keypad' } }));
        return;
      }
      const kind = KINDS.find((k) => ctxOf(k) === m.context);
      if (m.event === 'setImage') {
        const uri = m.payload.image;
        const svg = decodeURIComponent(uri.replace(/^data:image\/svg\+xml;charset=utf8,/, ''));
        out({ ev: 'setImage', kind, svg });
      } else out({ ev: m.event, kind });
    });
    rl.on('line', (line) => {
      const t = line.trim();
      const [cmd, k] = t.split(' ');
      const rest = t.split(' ').slice(2).join(' ');
      if (cmd === 'settings') { settings[k] = JSON.parse(rest); ws.send(JSON.stringify({ event: 'didReceiveSettings', action: PREFIX + k, context: ctxOf(k), device: 'dev', payload: { settings: settings[k] } })); }
      if (cmd === 'press') ws.send(JSON.stringify({ event: 'keyDown', action: PREFIX + k, context: ctxOf(k), device: 'dev', payload: { settings: settings[k] || {}, isInMultiAction: false } }));
      if (cmd === 'quit') process.exit(0);
    });
  });
});
const rl = readline.createInterface({ input: process.stdin });
