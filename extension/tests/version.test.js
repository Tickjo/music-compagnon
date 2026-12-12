// Les scripts de page annoncent leur version dans chaque état ; le menu de l'extension la compare à celle du manifest pour dire
// « script ancien : actualise l'onglet ». Elles doivent donc rester identiques : node tests/version.test.js
'use strict';
const fs = require('fs'), path = require('path'), assert = require('assert');
const root = path.join(__dirname, '..');
const manifest = JSON.parse(fs.readFileSync(path.join(root, 'manifest.json'), 'utf8')).version;
for (const f of ['hook.js', 'spotify.js', 'video.js']) {
  const m = /HOOK_VERSION = '([\d.]+)'/.exec(fs.readFileSync(path.join(root, 'page', f), 'utf8'));
  assert.ok(m, f + ' : HOOK_VERSION introuvable');
  assert.strictEqual(m[1], manifest, `${f} : HOOK_VERSION ${m[1]} ≠ manifest ${manifest}`);
}
console.log('versions des scripts de page = manifest (' + manifest + ') : OK');
