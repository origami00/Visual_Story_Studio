export type Accepted = { cursor: string; total: number };

export function sameOriginPath(path: string, origin: string): string {
  if (!path.startsWith('/') || path.startsWith('//')) throw new Error('relative API path required');
  const url = new URL(path, origin);
  if (url.origin !== origin) throw new Error('exact origin required');
  return url.pathname + url.search;
}

// This minimal probe deliberately supports one JSON data line per SSE frame.
export function frames(text: string): Accepted[] {
  return text.split(/\r?\n\r?\n/).filter(Boolean).filter(x => !x.startsWith(':')).map(block => {
    const lines = block.split(/\r?\n/);
    const cursor = lines.find(x => x.startsWith('id: '))?.slice(4);
    const data = lines.find(x => x.startsWith('data: '))?.slice(6);
    if (!cursor || !data) throw new Error('invalid probe frame');
    const parsed: unknown = JSON.parse(data);
    if (typeof parsed !== 'object' || parsed === null || !('total' in parsed) || typeof parsed.total !== 'number') throw new Error('invalid probe data');
    return { cursor, total: parsed.total };
  });
}

export function database(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('vss-t04-synthetic', 1);
    request.onupgradeneeded = () => request.result.createObjectStore('accepted');
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export async function apply(scope: string, next: Accepted, abort = false): Promise<void> {
  const db = await database();
  try {
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction('accepted', 'readwrite');
      // Both writes share a transaction; injected abort after the first queued write
      // must leave neither the state nor cursor advanced.
      tx.objectStore('accepted').put({ total: next.total }, `${scope}:state`);
      if (abort) tx.abort();
      else tx.objectStore('accepted').put(next.cursor, `${scope}:cursor`);
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(new Error('transaction aborted'));
      tx.onerror = () => reject(tx.error);
    });
  } finally { db.close(); }
}

export async function read(scope: string): Promise<Accepted | null> {
  const db = await database();
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction('accepted', 'readonly');
      const state = tx.objectStore('accepted').get(`${scope}:state`);
      const cursor = tx.objectStore('accepted').get(`${scope}:cursor`);
      tx.oncomplete = () => resolve(state.result && cursor.result ? { total: state.result.total, cursor: cursor.result } : null);
      tx.onerror = () => reject(tx.error);
    });
  } finally { db.close(); }
}
