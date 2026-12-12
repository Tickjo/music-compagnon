// background.js — service worker MV3
// Garde une connexion WebSocket vers le bridge local (127.0.0.1) et fait le lien avec les onglets du lecteur web
// (Deezer, Spotify, YouTube, Twitch). L'application décide quelles plateformes sont ACTIVES (message {type:'platforms'}, plusieurs
// possibles en même temps) : l'état de chacune est relayé avec son champ `provider`, et c'est l'application qui choisit laquelle
// afficher. Les commandes portent `provider` et sont routées vers l'onglet de CETTE plateforme (jamais d'un autre).
// Ancienne application : {type:'platform'} = une seule plateforme active.

'use strict';

const DEFAULT_PORT = 47653;
const tabs = new Map(); // tabId -> { state, ts }
let ws = null;
let wsOpen = false;
let reconnectTimer = null;
let backoff = 2000;
let cfg = { token: '', port: DEFAULT_PORT };
let lastBridgeError = null;
let active = ['deezer']; // plateformes actives (défaut = comportement historique : Deezer)
let party = null; // dernier suivi de l'écoute en groupe envoyé par l'application (menu de l'extension)
const recentOpen = new Map(); // « provider:trackId » → moment du dernier openTrack traité (anti-doublon)
let hubMulti = false; // l'application sait envoyer la liste complète des plateformes actives

const PLATFORMS = ['deezer', 'spotify', 'youtube', 'twitch'];
const asPlatform = (p) => (PLATFORMS.includes(p) ? p : 'deezer');
const providerOf = (st) => asPlatform(st && st.provider);

async function loadConfig() {
  const s = await chrome.storage.local.get(['token', 'port']);
  cfg = { token: (s.token || '').trim(), port: Number.isInteger(s.port) ? s.port : DEFAULT_PORT };
}

// Onglet « au premier plan » : l'onglet actif de la dernière fenêtre du navigateur utilisée. Quand plusieurs onglets / fenêtres d'une
// même plateforme sont ouverts (deux fenêtres YouTube, par exemple), c'est CELUI-LÀ qui compte : sinon l'application bascule en boucle
// de l'un à l'autre à chaque mise à jour d'état. Aller dans un autre programme (un jeu) ne change rien : on garde le dernier onglet vu.
let fgTab = null;
const fgAt = new Map(); // id d'onglet → dernier moment où il était au premier plan

async function refreshForeground() {
  try {
    if (!chrome.windows || !chrome.windows.getLastFocused) return;
    const w = await chrome.windows.getLastFocused({ populate: true });
    const t = w && w.state !== 'minimized' && (w.tabs || []).find((x) => x.active);
    if (!t || fgTab === t.id) return;
    fgTab = t.id;
    fgAt.set(t.id, Date.now());
    pushAll(); // le meilleur onglet a peut-être changé
  } catch (e) { /* ignore */ }
}

/** Meilleur onglet d'une plateforme : le premier plan, puis celui qui joue, puis le plus récemment au premier plan, puis le plus récent. */
function activeTabId(p) {
  let best = null;
  const rank = ([id, t]) => [id === fgTab ? 1 : 0, t.state && t.state.playing ? 1 : 0, fgAt.get(id) || 0, t.ts];
  for (const e of tabs) {
    if (e[1].provider !== p) continue;
    if (!best) { best = e; continue; }
    const a = rank(e), b = rank(best);
    for (let i = 0; i < a.length; i++) { if (a[i] !== b[i]) { if (a[i] > b[i]) best = e; break; } }
  }
  return best ? best[0] : null;
}

function currentState(p) {
  const id = activeTabId(p);
  return id === null ? null : tabs.get(id).state;
}

function countTabs(p) {
  let n = 0;
  for (const t of tabs.values()) if (t.provider === p) n++;
  return n;
}

/** Plateforme « principale » pour la popup : la première active qui a un onglet, sinon la première active. */
/** Ce que le menu montre d'une plateforme active : onglets, état de lecture, version du script de page. */
function platformInfo(p) {
  const id = activeTabId(p);
  const t = id === null ? null : tabs.get(id);
  const st = t && t.state;
  return {
    id: p, tabs: countTabs(p), seenMs: t ? Date.now() - t.ts : null,
    title: st && st.title || null, artist: st && st.artist || null, playing: !!(st && st.playing), ad: !!(st && st.ad),
    position: st && st.position || 0, duration: st && st.duration || 0, volume: st && typeof st.volume === 'number' ? st.volume : null,
    hook: st && st.hook || null,
  };
}

function mainPlatform() { return active.find((p) => countTabs(p) > 0) || active[0]; }

/** Envoie l'état de chaque plateforme active qui a un onglet : l'application tranche. Idempotent. (Les plateformes sans onglet n'ont
 *  rien à vider : l'application efface tout quand l'extension se déconnecte, et la fermeture d'un onglet envoie un état vide.) */
function pushAll() {
  for (const p of active) { const st = currentState(p); if (st) sendToBridge({ type: 'state', provider: p, state: st }); }
}

const SITES = { deezer: 'https://www.deezer.com/', spotify: 'https://open.spotify.com/', youtube: 'https://www.youtube.com/', twitch: 'https://www.twitch.tv/' };
const pendingCmds = new Map(); // id de commande → { action, at } (pour le menu : dernière commande reçue et son résultat)
let lastCmd = null;
let bridgeSince = 0;

function sendToBridge(obj) {
  if (obj && obj.type === 'result') {
    const c = pendingCmds.get(obj.id);
    pendingCmds.delete(obj.id);
    if (c) lastCmd = { action: c.action, at: c.at, ok: !!obj.ok, error: obj.error || null };
  }
  if (ws && wsOpen) { try { ws.send(JSON.stringify(obj)); } catch (e) { /* ignore */ } }
}

function scheduleReconnect() {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => { reconnectTimer = null; connect(); }, backoff);
  backoff = Math.min(backoff * 2, 30000);
}

async function connect() {
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  await loadConfig();
  if (!cfg.token) { lastBridgeError = 'no_token'; return; }
  try {
    ws = new WebSocket(`ws://127.0.0.1:${cfg.port}`);
  } catch (e) { lastBridgeError = 'bad_port'; scheduleReconnect(); return; }

  ws.onopen = () => {
    wsOpen = true; backoff = 2000; lastBridgeError = null; bridgeSince = Date.now();
    ws.send(JSON.stringify({ type: 'hello', role: 'extension', token: cfg.token, version: chrome.runtime.getManifest().version }));
    pushAll();
  };
  ws.onmessage = (ev) => { try { onBridgeMessage(JSON.parse(ev.data)); } catch (e) { /* ignore */ } };
  ws.onclose = (ev) => {
    wsOpen = false; ws = null; party = null;
    lastBridgeError = ev.code === 4403 ? 'bad_token' : 'bridge_offline';
    if (ev.code !== 4403) scheduleReconnect(); // jeton refusé : inutile de boucler
  };
  ws.onerror = () => { /* onclose suit */ };
}

function onBridgeMessage(msg) {
  if (msg.type === 'platforms') {
    const list = Array.isArray(msg.platforms) ? [...new Set(msg.platforms.filter((p) => PLATFORMS.includes(p)))] : [];
    active = list.length ? list : ['deezer'];
    hubMulti = true;
    pushAll(); // les plateformes retirées ne sont plus relayées ; les nouvelles sont envoyées tout de suite
    return;
  }
  if (msg.type === 'party') {
    party = msg.active ? msg : null;
    return;
  }
  if (msg.type === 'reload') {
    // L'application vient d'écrire une nouvelle version des fichiers : on se recharge pour la prendre en compte.
    setTimeout(() => chrome.runtime.reload(), 300);
    return;
  }
  if (msg.type === 'platform') {
    // Ancienne application (une seule plateforme) : ignoré dès qu'on reçoit la liste complète.
    if (!hubMulti) {
      const p = asPlatform(msg.platform);
      if (active.length !== 1 || active[0] !== p) { active = [p]; pushAll(); }
    }
    return;
  }
  if (msg.type !== 'cmd') return;
  if (pendingCmds.size > 50) pendingCmds.clear();
  pendingCmds.set(msg.id, { action: String(msg.action || ''), at: Date.now() });
  dispatchCmd(msg, 0);
}

// Le service worker vient peut-être de se réveiller : sa liste d'onglets est vide jusqu'au prochain état envoyé par les pages
// (≈ 1 s). Plutôt que d'échouer tout de suite (« no_deezer_tab »), on réessaie un court instant ; de même quand le message
// n'atteint pas l'onglet (script de page en cours de chargement).
const OPEN_DEDUP_MS = 20000;

// Ouvre la vidéo YouTube de la session dans un NOUVEL onglet (aucun onglet YouTube connu). Quand un onglet est connu, la commande lui est
// envoyée normalement : l'application ne le demande que si cet onglet est sur l'accueil ou déjà sur la vidéo de la session, jamais
// quand tu regardes autre chose (voir party.rs).
async function openYoutube(msg) {
  const t = Math.max(0, Math.min(86400, Math.floor(Number(msg.seconds) || 0)));
  await chrome.tabs.create({ url: `https://www.youtube.com/watch?v=${msg.trackId}&t=${t}s` });
}

function dispatchCmd(msg, attempt) {
  const p = msg.provider ? asPlatform(msg.provider) : active[0];
  // Une même demande d'ouverture arrive plusieurs fois (relances de l'application pendant que l'onglet se charge) : une seule suffit.
  if (attempt === 0 && msg.action === 'openTrack' && typeof msg.trackId === 'string') {
    const key = `${p}:${msg.trackId}`, now = Date.now();
    for (const [k, at] of recentOpen) if (now - at > OPEN_DEDUP_MS) recentOpen.delete(k);
    if (recentOpen.has(key)) { sendToBridge({ type: 'result', id: msg.id, ok: true }); return; }
    recentOpen.set(key, now);
  }
  const id = active.includes(p) ? activeTabId(p) : null;
  if (id === null) {
    if (attempt < 8 && active.includes(p)) { setTimeout(() => dispatchCmd(msg, attempt + 1), 300); return; }
    // Écoute en groupe : aucun onglet YouTube ouvert → on ouvre la vidéo dans un nouvel onglet (à la bonne seconde).
    if (msg.action === 'openTrack' && p === 'youtube' && active.includes(p) && typeof msg.trackId === 'string' && /^[\w-]{11}$/.test(msg.trackId)) {
      openYoutube(msg)
        .then(() => sendToBridge({ type: 'result', id: msg.id, ok: true }))
        .catch(() => { recentOpen.delete(`youtube:${msg.trackId}`); sendToBridge({ type: 'result', id: msg.id, ok: false, error: 'no_youtube_tab' }); });
      return;
    }
    sendToBridge({ type: 'result', id: msg.id, ok: false, error: `no_${p}_tab` });
    return;
  }
  chrome.tabs.sendMessage(id, { type: 'cmd', cmd: msg }).catch(() => {
    if (attempt < 3) { setTimeout(() => dispatchCmd(msg, attempt + 1), 300); return; }
    if (msg.action === 'openTrack') recentOpen.delete(`${p}:${msg.trackId}`);
    sendToBridge({ type: 'result', id: msg.id, ok: false, error: 'tab_unreachable' });
  });
}

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (msg && msg.type === 'page' && sender.tab) {
    const p = msg.payload || {};
    if (p.kind === 'state') {
      tabs.set(sender.tab.id, { state: p.state, provider: providerOf(p.state), ts: Date.now() });
      connect();
      // Seul le meilleur onglet de chaque plateforme ACTIVE est relayé (pas de mélange entre onglets d'une même plateforme).
      const pv = providerOf(p.state);
      if (active.includes(pv) && activeTabId(pv) === sender.tab.id) sendToBridge({ type: 'state', state: p.state });
    } else if (p.kind === 'playlists') {
      if (!active.includes(tabs.get(sender.tab.id)?.provider)) return false;
      sendToBridge({ type: 'playlists', items: p.items });
    } else if (p.kind === 'tracks') {
      if (!active.includes(tabs.get(sender.tab.id)?.provider)) return false;
      sendToBridge({ type: 'tracks', playlistId: p.playlistId, items: p.items });
    } else if (p.kind === 'result') {
      sendToBridge({ type: 'result', id: p.id, ok: p.ok, error: p.error });
    }
    return false;
  }
  if (msg && msg.type === 'getStatus') {
    loadConfig().then(() => { const mp = mainPlatform(); sendResponse({
      hasToken: !!cfg.token, port: cfg.port, bridge: wsOpen, bridgeError: lastBridgeError,
      platform: mp, active, tabs: countTabs(mp), state: currentState(mp), extVersion: chrome.runtime.getManifest().version, party,
      bridgeSince, lastCmd, platforms: active.map(platformInfo),
    }); });
    return true;
  }
  if (msg && (msg.type === 'focusTab' || msg.type === 'reloadTab' || msg.type === 'openSite')) {
    const p = asPlatform(msg.provider);
    const id = activeTabId(p);
    const done = (ok) => sendResponse({ ok });
    try {
      if (msg.type === 'openSite' || id === null) {
        if (msg.type === 'reloadTab') { done(false); return true; }
        chrome.tabs.create({ url: SITES[p] }).then(() => done(true), () => done(false));
      } else if (msg.type === 'reloadTab') {
        chrome.tabs.reload(id).then(() => done(true), () => done(false));
      } else {
        chrome.tabs.update(id, { active: true })
          .then((t) => (t && t.windowId !== undefined && chrome.windows ? chrome.windows.update(t.windowId, { focused: true }) : null))
          .then(() => done(true), () => done(false));
      }
    } catch (e) { done(false); }
    return true;
  }
  if (msg && msg.type === 'reconnect') {
    if (ws) { try { ws.close(); } catch (e) { /* ignore */ } }
    backoff = 2000;
    connect().then(() => sendResponse({ ok: true }));
    return true;
  }
  return false;
});

try {
  chrome.tabs.onActivated.addListener(() => { refreshForeground(); });
  chrome.windows.onFocusChanged.addListener(() => { refreshForeground(); });
} catch (e) { /* ignore */ }

chrome.tabs.onRemoved.addListener((id) => {
  const had = tabs.get(id);
  tabs.delete(id);
  // Plus d'onglet pour cette plateforme : état vide AVEC son provider (sinon l'application ne saurait pas laquelle s'est arrêtée).
  if (had && active.includes(had.provider)) sendToBridge({ type: 'state', provider: had.provider, state: currentState(had.provider) });
});

chrome.storage.onChanged.addListener((_c, area) => {
  if (area !== 'local') return;
  if (ws) { try { ws.close(); } catch (e) { /* ignore */ } }
  backoff = 2000;
  connect();
});

// Réveille le service worker régulièrement pour garder la connexion (minimum MV3 : 30 s).
chrome.alarms.create('keepalive', { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener(() => { connect(); });

refreshForeground();
chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener(connect);
connect();
