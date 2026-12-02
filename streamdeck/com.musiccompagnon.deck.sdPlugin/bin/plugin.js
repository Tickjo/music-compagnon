'use strict';
// Point d'entrée lancé par l'application Stream Deck (Node.js fourni par Stream Deck).
// Protocole Stream Deck : arguments -port -pluginUUID -registerEvent -info, puis événements JSON sur WebSocket.

const WebSocket = require('ws');
const { Bridge, FEATURES, PLATFORMS, OVERLAY_OPTIONS, featureImage, switchImage, valueImage, actionImage, keyImage, nowPlayingImage, stepOf, VOLUME_STEP } = require('../lib/core');

const PREFIX = 'com.musiccompagnon.deck.';

function arg(name) {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : undefined;
}

const port = arg('-port');
const pluginUUID = arg('-pluginUUID');
const registerEvent = arg('-registerEvent');
if (!port || !pluginUUID || !registerEvent) {
  console.error('Lancé hors Stream Deck : arguments -port/-pluginUUID/-registerEvent manquants.');
  process.exit(1);
}

process.on('unhandledRejection', () => {});
process.on('uncaughtException', () => {});

const contexts = new Map(); // context -> { action: UUID, settings: options choisies dans l'inspecteur de la touche }
const coverCache = { url: null, data: null, loading: null };
let sd = null;

function send(obj) {
  if (sd && sd.readyState === WebSocket.OPEN) sd.send(JSON.stringify(obj));
}

/** Télécharge la pochette (https uniquement, 2 Mo max) et la renvoie en data-URI ; null en cas d'échec. */
async function loadCover(url) {
  if (!url || !/^https:\/\//i.test(url)) return null;
  if (coverCache.url === url) return coverCache.data;
  coverCache.url = url; coverCache.data = null;
  try {
    const r = await fetch(url, { signal: AbortSignal.timeout(5000) });
    if (!r.ok) return null;
    const buf = Buffer.from(await r.arrayBuffer());
    if (buf.length > 2 * 1024 * 1024) return null;
    const type = (r.headers.get('content-type') || 'image/jpeg').split(';')[0];
    if (!/^image\/(jpeg|png|webp)$/.test(type)) return null;
    coverCache.data = `data:${type};base64,${buf.toString('base64')}`;
  } catch (_) { coverCache.data = null; }
  return coverCache.data;
}

async function render(context, info) {
  try {
    await renderUnsafe(context, info);
  } catch (_) { /* un dessin raté ne doit jamais arrêter le plugin */ }
}

const pick = (obj, key, fallback) => (Object.prototype.hasOwnProperty.call(obj, key) ? key : fallback);
const pct = (x) => (typeof x === 'number' ? `${Math.round(x * 100)} %` : null);

async function renderUnsafe(context, info) {
  const { action, settings } = info;
  const view = bridge.view();
  const kind = action.slice(PREFIX.length);
  const f = bridge.features;
  let image;
  if (kind === 'platform') {
    const p = pick(PLATFORMS, settings.platform, 'deezer');
    image = switchImage(PLATFORMS[p], view, f[`platform_${p}`]);
  } else if (kind === 'overlayopt') {
    const o = pick(OVERLAY_OPTIONS, settings.option, 'animations');
    image = switchImage(OVERLAY_OPTIONS[o], view, f[`opt_${o}`]);
  } else if (kind === 'overlaysize') {
    image = valueImage('Taille', pct(f.scale), settings.dir === 'down' ? -1 : 1, view);
  } else if (kind === 'overlayopacity') {
    image = valueImage('Opacité', pct(f.opacity), settings.dir === 'down' ? -1 : 1, view);
  } else if (kind === 'overlaystyle') {
    image = actionImage('style', 'Style', typeof f.style_label === 'string' ? f.style_label : '…', view, false);
  } else if (kind === 'overlaymove') {
    const blocked = f.overlay === false ? 'Overlay OFF' : f.opt_drag_anywhere === true ? 'Clic gauche' : null;
    image = actionImage('move', 'Déplacer', f.moving === true ? 'Terminer' : blocked, view, f.moving === true);
  } else if (kind === 'playlists') {
    image = actionImage('playlists', 'Playlists', null, view, false);
  } else if (kind.startsWith('feat-')) {
    const id = kind.slice(5);
    image = featureImage(id, view, bridge.features[id]);
  } else if (kind === 'nowplaying') {
    let cover = null;
    if (view.kind === 'track' && view.cover) {
      cover = coverCache.url === view.cover ? coverCache.data : null;
      if (coverCache.url !== view.cover) loadCover(view.cover).then(() => renderAll()); // l'image arrive après, on redessine
    }
    image = nowPlayingImage(view, cover);
  } else {
    image = keyImage(kind, view);
  }
  send({ event: 'setImage', context, payload: { image, target: 0 } });
}

function renderAll() {
  for (const [ctx, info] of contexts) render(ctx, info);
}

const bridge = new Bridge({ onChange: renderAll, log: () => {} });

async function press(action, settings) {
  const kind = action.slice(PREFIX.length);
  const step = stepOf(settings, 0.1);
  if (kind.startsWith('feat-')) return bridge.setFeature(kind.slice(5));
  switch (kind) {
    case 'platform': return bridge.togglePlatform(pick(PLATFORMS, settings.platform, 'deezer'));
    case 'overlayopt': return bridge.toggleOption(pick(OVERLAY_OPTIONS, settings.option, 'animations'));
    case 'overlaysize': return bridge.adjust('scale', settings.dir === 'down' ? -step : step);
    case 'overlayopacity': return bridge.adjust('opacity', settings.dir === 'down' ? -step : step);
    case 'overlaystyle': return bridge.style(settings.dir === 'prev' ? -1 : 1);
    case 'overlaymove': return bridge.ui('move');
    case 'playlists': return bridge.ui('playlists');
    case 'playpause': case 'nowplaying': return bridge.toggle();
    case 'next': return bridge.next();
    case 'previous': return bridge.prev();
    case 'volup': return bridge.volume(+stepOf(settings, VOLUME_STEP));
    case 'voldown': return bridge.volume(-stepOf(settings, VOLUME_STEP));
    default: return { ok: false, error: 'unknown_action' };
  }
}

function connect() {
  sd = new WebSocket(`ws://127.0.0.1:${port}`);
  sd.on('open', () => {
    send({ event: registerEvent, uuid: pluginUUID });
    bridge.start();
  });
  sd.on('message', async (data) => {
    let m; try { m = JSON.parse(String(data)); } catch (_) { return; }
    if (!m.context || !m.action || !String(m.action).startsWith(PREFIX)) return;
    const settings = (m.payload && m.payload.settings && typeof m.payload.settings === 'object') ? m.payload.settings : {};
    if (m.event === 'willAppear') { const info = { action: m.action, settings }; contexts.set(m.context, info); render(m.context, info); }
    else if (m.event === 'didReceiveSettings') { const info = { action: m.action, settings }; contexts.set(m.context, info); render(m.context, info); }
    else if (m.event === 'willDisappear') contexts.delete(m.context);
    else if (m.event === 'keyDown') {
      // les réglages de la touche à l'instant de l'appui (ceux du dernier didReceiveSettings / willAppear ; ceux de l'événement sinon)
      const cur = contexts.get(m.context);
      const r = await press(m.action, cur ? cur.settings : settings);
      if (!r.ok) send({ event: 'showAlert', context: m.context });
    }
  });
  sd.on('close', () => { bridge.stop(); process.exit(0); }); // Stream Deck relance le plugin au besoin
  sd.on('error', () => {});
}

connect();
