import type { WinAtlasTransport } from '../transport/types';

interface IconStore {
  revision: number;
  cache: Map<string, string | null>;
  pending: Set<string>;
  inFlight: Set<string>;
  listeners: Map<string, Set<() => void>>;
  timer: number | null;
}

const stores = new WeakMap<WinAtlasTransport, IconStore>();

function getStore(transport: WinAtlasTransport, revision: number): IconStore {
  let store = stores.get(transport);
  if (!store) {
    store = {
      revision,
      cache: new Map(),
      pending: new Set(),
      inFlight: new Set(),
      listeners: new Map(),
      timer: null,
    };
    stores.set(transport, store);
  } else if (store.revision !== revision) {
    store.revision = revision;
    store.cache.clear();
    store.pending.clear();
    store.inFlight.clear();
    if (store.timer !== null) {
      window.clearTimeout(store.timer);
      store.timer = null;
    }
  }
  return store;
}

function notifyIds(store: IconStore, ids: string[]): void {
  for (const id of ids) {
    const subs = store.listeners.get(id);
    if (!subs) continue;
    for (const cb of subs) {
      cb();
    }
  }
}

function flushQueue(transport: WinAtlasTransport, store: IconStore, targetRevision: number): void {
  store.timer = null;
  if (store.revision !== targetRevision || store.pending.size === 0) return;

  const allPending = Array.from(store.pending);
  store.pending.clear();

  const CHUNK = 40;
  for (let i = 0; i < allPending.length; i += CHUNK) {
    const batch = allPending.slice(i, i + CHUNK);
    for (const id of batch) {
      store.inFlight.add(id);
    }

    void transport
      .getAppIcons(batch)
      .then((map) => {
        if (store.revision !== targetRevision) return;
        for (const id of batch) {
          store.inFlight.delete(id);
          const val = map && Object.prototype.hasOwnProperty.call(map, id) ? map[id] : null;
          store.cache.set(id, typeof val === 'string' && val.length > 0 ? val : null);
        }
        notifyIds(store, batch);
      })
      .catch(() => {
        if (store.revision !== targetRevision) return;
        for (const id of batch) {
          store.inFlight.delete(id);
          store.cache.set(id, null);
        }
        notifyIds(store, batch);
      });
  }
}

/** 读取缓存中的应用图标（未命中返回 undefined，已确定无图标返回 null） */
export function getCachedAppIcon(
  transport: WinAtlasTransport,
  revision: number,
  appId: string,
): string | null | undefined {
  const store = getStore(transport, revision);
  if (!store.cache.has(appId)) return undefined;
  return store.cache.get(appId);
}

/** 订阅并按 16ms 窗口合并批量向后端请求真实应用图标，避免列表逐行触发多次 IPC */
export function subscribeAppIcon(
  transport: WinAtlasTransport,
  revision: number,
  appId: string,
  onChange: () => void,
): () => void {
  const store = getStore(transport, revision);
  let set = store.listeners.get(appId);
  if (!set) {
    set = new Set();
    store.listeners.set(appId, set);
  }
  set.add(onChange);

  if (!store.cache.has(appId) && !store.inFlight.has(appId) && !store.pending.has(appId)) {
    store.pending.add(appId);
    if (store.timer === null) {
      store.timer = window.setTimeout(() => flushQueue(transport, store, revision), 16);
    }
  }

  return () => {
    const cur = store.listeners.get(appId);
    if (cur) {
      cur.delete(onChange);
      if (cur.size === 0) store.listeners.delete(appId);
    }
  };
}
