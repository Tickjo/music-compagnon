'use strict';
const $ = (id) => document.getElementById(id);
const MSG = {
  no_token: 'jeton manquant', bad_token: 'jeton refusé', bridge_offline: 'bridge injoignable (lancé ?)', bad_port: 'port invalide',
};

function set(el, text, cls) { el.textContent = text; el.className = cls; }

async function refresh() {
  const s = await chrome.runtime.sendMessage({ type: 'getStatus' });
  if (!$('port').value) $('port').value = s.port;
  if (s.bridge) set($('bridge'), 'connecté', 'ok');
  else set($('bridge'), MSG[s.bridgeError] || 'déconnecté', 'ko');
  const NAMES = { deezer: 'Deezer', spotify: 'Spotify', youtube: 'YouTube', twitch: 'Twitch' };
  const P = { deezer: ['Deezer', 'deezer.com'], spotify: ['Spotify', 'open.spotify.com'], youtube: ['YouTube', 'youtube.com'], twitch: ['Twitch', 'twitch.tv'] }[s.platform] || ['Deezer', 'deezer.com'];
  $('plat').textContent = (s.active && s.active.length > 1 ? s.active.map((p) => NAMES[p] || p).join(' + ') : P[0]);
  $('tablbl').textContent = 'Onglet ' + P[0];
  if (s.tabs > 0) set($('tab'), 'détecté', 'ok'); else set($('tab'), `aucun (ouvre ${P[1]})`, 'ko');
  const st = s.state;
  if (!st) set($('hook'), '—', 'mut');
  else if (st.hook === s.extVersion) set($('hook'), 'à jour (v' + st.hook + ')', 'ok');
  else set($('hook'), 'ANCIEN : actualise l\'onglet (F5)', 'ko');
  if (st && st.title) set($('track'), `${st.playing ? '▶' : '⏸'} ${st.title}`.slice(0, 32), 'ok'); else set($('track'), '—', 'mut');
}

$('save').onclick = async () => {
  const token = $('token').value.trim();
  const port = parseInt($('port').value, 10);
  const data = {};
  if (token) data.token = token;
  if (Number.isInteger(port)) data.port = port;
  await chrome.storage.local.set(data);
  $('token').value = '';
  setTimeout(refresh, 600);
};
$('re').onclick = async () => { await chrome.runtime.sendMessage({ type: 'reconnect' }); setTimeout(refresh, 600); };

refresh();
setInterval(refresh, 1500);
