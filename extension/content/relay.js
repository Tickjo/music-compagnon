// content/relay.js — monde ISOLATED
// Fait passer les messages entre le script de page (monde MAIN, qui voit Deezer) et le service worker.
(function () {
  'use strict';
  const CH_PAGE = '__MO_PAGE__';
  const CH_CMD = '__MO_CMD__';

  function toBackground(payload) {
    try {
      chrome.runtime.sendMessage({ type: 'page', payload }).catch(() => {});
    } catch (e) {
      // Extension rechargée : ce content script est orphelin, on arrête d'écouter.
      window.removeEventListener('message', onPageMessage);
    }
  }

  function onPageMessage(ev) {
    if (ev.source !== window || !ev.data || ev.data.channel !== CH_PAGE) return;
    toBackground(ev.data.payload);
  }
  window.addEventListener('message', onPageMessage);

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg && msg.type === 'cmd' && msg.cmd) {
      window.postMessage({ channel: CH_CMD, cmd: msg.cmd }, window.location.origin);
    }
  });
})();
