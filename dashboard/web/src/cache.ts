import type { Snapshot } from "./protocol";

export type Committed = { cache_id: string; snapshot: Snapshot; cursor: string };
const prefix = "vss-round-";
const remove = (name: string) => new Promise<void>((resolve,reject) => {
  const req = indexedDB.deleteDatabase(name);
  req.onsuccess = () => resolve();
  req.onerror = () => reject(req.error);
});

export class DocumentCache {
  readonly id = crypto.randomUUID();
  private readonly name = prefix + this.id;
  private db?: IDBDatabase;
  private closed = false;
  private release?: () => void;

  async open() {
    // Locks also distinguish an abandoned database after a browser crash from
    // another live tab. A lock is acquired before the database becomes visible.
    const lifetime = new Promise<void>(resolve => { this.release = resolve; });
    await new Promise<void>((resolve,reject) => {
      void navigator.locks.request(this.name, async () => {
        if (this.closed) throw new Error("文档已关闭");
        this.db = await new Promise<IDBDatabase>((ok,fail) => {
          const req = indexedDB.open(this.name, 1);
          req.onupgradeneeded = () => req.result.createObjectStore("projection");
          req.onsuccess = () => ok(req.result);
          req.onerror = () => fail(req.error);
        });
        if (this.closed) { this.db.close(); throw new Error("文档已关闭"); }
        resolve();
        await lifetime;
      }).catch(reject);
    });
    void this.collectAbandoned().catch(() => {});
  }

  private async collectAbandoned() {
    for (const {name} of await indexedDB.databases()) {
      if (!name || name === this.name || !/^vss-round-[a-f0-9-]{36}$/.test(name)) continue;
      await navigator.locks.request(name,{ifAvailable:true}, async lock => {
        if (lock) await remove(name);
      });
    }
  }

  async commit(snapshot: Snapshot, cursor: string): Promise<Committed> {
    const entry: Committed = { cache_id:this.id, snapshot, cursor };
    await this.write(store => store.put(entry,"current"));
    return entry;
  }

  clear() { return this.write(store => store.delete("current")); }

  private write(operation: (store: IDBObjectStore) => void) {
    return new Promise<void>((resolve,reject) => {
      if (!this.db || this.closed) throw new Error("本机缓存不可用");
      const tx = this.db.transaction("projection","readwrite",{durability:"strict"});
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(tx.error ?? new Error("本机缓存提交失败"));
      operation(tx.objectStore("projection"));
    });
  }

  dispose() {
    if (this.closed) return;
    this.closed = true;
    this.db?.close();
    void remove(this.name).catch(() => {}).finally(() => this.release?.());
  }
}
