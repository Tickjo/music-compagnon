'use strict';
const $ = (id) => document.getElementById(id);
const MSG = {
  no_token: 'jeton manquant', bad_token: 'jeton refusé', bridge_offline: 'bridge injoignable (lancé ?)', bad_port: 'port invalide',
};

function set(el, text, cls) { el.textContent = text; el.className = cls; }

const NAMES = { deezer: 'Deezer', spotify: 'Spotify', youtube: 'YouTube', twitch: 'Twitch' };
const fmt = (s) => { s = Math.max(0, Math.floor(s || 0)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`; };
const ago = (ms) => (ms < 5000 ? 'à l\'instant' : ms < 60000 ? `il y a ${Math.round(ms / 1000)} s` : `il y a ${Math.round(ms / 60000)} min`);
const send = (m) => chrome.runtime.sendMessage(m);

function platformCard(p, extVersion) {
  const card = document.createElement('div');
  card.className = 'card';
  const head = document.createElement('div');
  head.className = 'head';
  head.title = p.tabs > 0 ? 'Aller à l\'onglet' : 'Ouvrir le site';
  const name = document.createElement('span');
  name.textContent = NAMES[p.id] || p.id;
  const st = document.createElement('span');
  if (p.tabs === 0) { st.textContent = 'aucun onglet — ouvrir'; st.className = 'ko'; }
  else if (p.ad) { st.textContent = '📢 publicité'; st.className = 'mut'; }
  else if (p.title) { st.textContent = p.playing ? '▶ lecture' : '⏸ pause'; st.className = p.playing ? 'ok' : 'mut'; }
  else { st.textContent = 'rien en cours'; st.className = 'mut'; }
  head.append(name, st);
  head.onclick = () => { send({ type: p.tabs > 0 ? 'focusTab' : 'openSite', provider: p.id }); window.close(); };
  card.append(head);
  if (p.title) {
    const sub = document.createElement('div');
    sub.className = 'sub';
    sub.textContent = [p.title, p.artist].filter(Boolean).join(' — ');
    sub.title = sub.textContent;
    card.append(sub);
    if (p.duration > 0) {
      const t = document.createElement('div');
      t.className = 'sub';
      t.textContent = `${fmt(p.position)} / ${fmt(p.duration)}` + (p.volume !== null ? ` · volume ${Math.round(p.volume * 100)} %` : '');
      const bar = document.createElement('div');
      bar.className = 'bar';
      const fill = document.createElement('i');
      fill.style.width = `${Math.min(100, (100 * p.position) / p.duration)}%`;
      bar.append(fill);
      card.append(t, bar);
    }
  }
  if (p.tabs > 1) {
    const n = document.createElement('div');
    n.className = 'sub';
    n.textContent = `${p.tabs} onglets ouverts (celui du premier plan est suivi)`;
    card.append(n);
  }
  if (p.tabs > 0) {
    const old = p.hook && p.hook !== extVersion;
    const acts = document.createElement('div');
    acts.className = 'acts';
    if (old) {
      const w = document.createElement('div');
      w.className = 'ko';
      w.textContent = `Script de page ancien (v${p.hook}) : actualise l'onglet`;
      card.append(w);
    }
    const reload = document.createElement('button');
    reload.className = old ? '' : 'sec';
    reload.textContent = 'Actualiser l\'onglet';
    reload.onclick = async () => { await send({ type: 'reloadTab', provider: p.id }); setTimeout(refresh, 800); };
    acts.append(reload);
    card.append(acts);
  }
  return card;
}

async function refresh() {
  const s = await chrome.runtime.sendMessage({ type: 'getStatus' });
  if (!$('port').value) $('port').value = s.port;
  $('ver').textContent = 'v' + s.extVersion;
  if (s.bridge) set($('bridge'), `connectée` + (s.bridgeSince ? ` ${ago(Date.now() - s.bridgeSince).replace('il y a ', 'depuis ')}` : ''), 'ok');
  else set($('bridge'), MSG[s.bridgeError] || 'déconnectée', 'ko');
  const lc = s.lastCmd;
  if (lc) set($('lastcmd'), `${lc.action} · ${lc.ok ? 'ok' : (lc.error || 'échec')} · ${ago(Date.now() - lc.at)}`.slice(0, 40), lc.ok ? 'ok' : 'ko');
  else set($('lastcmd'), 'aucune', 'mut');
  const box = $('plats');
  box.textContent = '';
  for (const p of s.platforms || []) box.append(platformCard(p, s.extVersion));
  renderParty(s.party);
  if (!s.hasToken) $('settings').open = true;
}

const PSTATE = { connected: ['connecté', 'ok'], connecting: ['connexion…', 'mut'], reconnecting: ['reconnexion…', 'ko'], failed: ['échec', 'ko'] };

function renderParty(p) {
  $('party').hidden = !p;
  if (!p) return;
  const [txt, cls] = PSTATE[p.status] || ['—', 'mut'];
  set($('pstate'), txt, cls);
  set($('pcode'), p.code || '—', p.code ? 'ok' : 'mut');
  $('pcode').title = p.code ? 'Cliquer pour copier le code' : '';
  $('pcode').onclick = () => { if (p.code) { try { navigator.clipboard.writeText(p.code); $('pcode').textContent = 'copié ✓'; } catch (e) { /* ignore */ } } };
  set($('pmode'), p.mode === 'all' ? 'tout le monde' : 'l\'hôte seul', 'mut');
  set($('pcount'), `${p.count}/${p.max}`, 'ok');
  set($('psess'), p.session ? `${p.session.playing ? '▶' : '⏸'} ${p.session.label}`.slice(0, 32) : '—', p.session ? 'ok' : 'mut');
  const box = $('pwho');
  box.textContent = '';
  for (const m of p.members || []) {
    const row = document.createElement('div');
    row.className = 'who' + (m.online ? '' : ' off');
    const name = document.createElement('span');
    name.textContent = `${m.host ? '★ ' : ''}${m.name}${m.you ? ' (toi)' : ''}`;
    const t = document.createElement('span');
    t.className = 't';
    t.textContent = m.track ? `${m.track.playing ? '▶' : '⏸'} ${m.track.label}` : (m.online ? '' : 'hors ligne');
    row.append(name, t);
    box.append(row);
  }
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
$('bridgerow').onclick = async () => { await chrome.runtime.sendMessage({ type: 'reconnect' }); setTimeout(refresh, 600); };
$('re').onclick = async () => { await chrome.runtime.sendMessage({ type: 'reconnect' }); setTimeout(refresh, 600); };

refresh();
setInterval(refresh, 1500);
