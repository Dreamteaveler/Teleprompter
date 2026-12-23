// Keep the native command surface explicit. Only the desktop shell can pick paths.
const pending = new Map();
const listeners = new Map();
let serial = 0;
window.__in = msg => {
  if (msg.id && pending.has(msg.id)) {
    const {resolve, reject} = pending.get(msg.id);
    pending.delete(msg.id);
    if (msg.error) reject(new Error(msg.error));
    else resolve(msg.value);
  } else if (msg.type) {
    listeners.get(msg.type)?.forEach(fn => fn(msg));
  }
};
export function on(type, listener) {
  if (!listeners.has(type)) listeners.set(type, new Set());
  listeners.get(type).add(listener);
  return () => listeners.get(type)?.delete(listener);
}
export function send(cmd, payload = {}) {
  window.ipc.postMessage(JSON.stringify({cmd, payload}));
}
export function call(cmd, payload = {}) {
  return new Promise((resolve, reject) => {
    const id = ++serial;
    pending.set(id, {resolve, reject});
    try { window.ipc.postMessage(JSON.stringify({id, cmd, payload})); }
    catch (error) { pending.delete(id); reject(error); }
  });
}
