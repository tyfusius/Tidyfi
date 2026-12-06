/* global chrome */
(() => {
  'use strict';

  if (globalThis.__TIDYFI_PLAYER_ATTACHED__) return;
  const provider = globalThis.TidyfiProvider;
  if (!provider) return;
  globalThis.__TIDYFI_PLAYER_ATTACHED__ = true;

  chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
    if (!message || typeof message.type !== 'string') return false;

    (async () => {
      try {
        if (message.type === 'ping') {
          sendResponse({ ok: true, provider: provider.name });
          return;
        }
        if (message.type === 'read-player') {
          sendResponse(provider.read());
          return;
        }
        if (message.type === 'command') {
          const cmd = message.command && typeof message.command === 'object'
            ? message.command
            : { action: message.action };
          const result = await provider.run(cmd);
          sendResponse({ ok: Boolean(result?.ok), result, state: provider.read() });
          return;
        }
        sendResponse({ ok: false, reason: 'unknown-message' });
      } catch (error) {
        sendResponse({ ok: false, error: error instanceof Error ? error.message : String(error) });
      }
    })();

    return true;
  });

  provider.checkPendingPlayIntent();

  const onRouteChange = () => {
    provider.checkPendingPlayIntent();
  };
  globalThis.addEventListener('popstate', onRouteChange);
  globalThis.addEventListener('hashchange', onRouteChange);
  globalThis.addEventListener('beforeunload', () => {
    provider.cleanup();
  });
})();
