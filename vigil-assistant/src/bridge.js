// Bridge between the page and the assistant process (wry IPC). Calls are
// answered by `_resolve`; streams (chat, sign-in) arrive on `_channel`;
// events from the native app (report, ask, settings) on `_emit`.
(() => {
  let next = 0;
  const pending = new Map();
  const channels = new Map();
  const listeners = new Map();
  window.__vigil = {
    call(cmd, args) {
      return new Promise((resolve, reject) => {
        const id = ++next;
        pending.set(id, [resolve, reject]);
        window.ipc.postMessage(JSON.stringify({ id, cmd, args: args || {} }));
      });
    },
    channel(onMessage) {
      const id = ++next;
      channels.set(id, onMessage);
      return id;
    },
    closeChannel(id) {
      channels.delete(id);
    },
    on(event, callback) {
      if (!listeners.has(event)) listeners.set(event, new Set());
      listeners.get(event).add(callback);
      return () => listeners.get(event).delete(callback);
    },
    _resolve(id, ok, value) {
      const p = pending.get(id);
      if (!p) return;
      pending.delete(id);
      p[ok ? 0 : 1](value);
    },
    _channel(id, message) {
      const c = channels.get(id);
      if (c) c(message);
    },
    _emit(event, payload) {
      const set = listeners.get(event);
      if (set) set.forEach((cb) => cb(payload));
    },
  };
})();
