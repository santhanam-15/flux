const handlers = new Map();
let tauriInitialized = false;

export const EVENT_NAMES = [
  'metadata:started',
  'metadata:completed',
  'metadata:failed',
  'download:queued',
  'download:started',
  'download:progress',
  'download:progress-batch',
  'download:paused',
  'download:resumed',
  'download:processing',
  'download:completed',
  'download:failed',
  'download:cancelled',
  'download:removed',
  'queue:updated',
  'playlist:loaded',
  'conversion:started',
  'conversion:progress',
  'conversion:completed',
  'conversion:failed',
  'engine:status',
  'network:status',
  'clipboard:url-detected',
];

export function onBackendEvent(eventName, callback) {
  if (!handlers.has(eventName)) handlers.set(eventName, new Set());
  handlers.get(eventName).add(callback);
  return () => handlers.get(eventName)?.delete(callback);
}

export function dispatchMockEvent(eventName, payload) {
  handlers.get(eventName)?.forEach((cb) => cb(payload));
}

export async function initEventBridge() {
  if (tauriInitialized) return;
  const tauriEvent = window.__TAURI__?.event;
  if (!tauriEvent?.listen) return;

  tauriInitialized = true;
  for (const name of EVENT_NAMES) {
    await tauriEvent.listen(name, (event) => {
      handlers.get(name)?.forEach((cb) => cb(event.payload));
    });
  }
}
