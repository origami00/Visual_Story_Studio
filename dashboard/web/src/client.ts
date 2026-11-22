import { DocumentCache, type Committed } from "./cache";
import { HttpError, action, frames, reconcile, snapshot } from "./protocol";
import { reportData, sealedReport, sessionDetail, type RevisionSelection } from "./reports";

export type View = { status: string; record?: Committed; code?: string; pairing?: boolean; retry?: boolean };
const base = "/api/v1/";
const overview = "project/overview?snapshot=full";
const stream = "events/stream";

async function request(path: string, signal: AbortSignal, options: RequestInit = {}) {
  const r = await fetch(base + path, { ...options, signal, mode:"same-origin", credentials:"omit", redirect:"error", cache:"no-store" });
  if (!r.ok) throw new HttpError(r.status);
  return r;
}

function delay(ms: number, signal: AbortSignal) {
  return new Promise<void>((resolve,reject) => {
    signal.throwIfAborted();
    const stop = () => { clearTimeout(timer); reject(signal.reason); };
    const timer = setTimeout(() => { signal.removeEventListener("abort",stop); resolve(); },ms);
    signal.addEventListener("abort",stop,{once:true});
  });
}
function message(status: number) {
  switch (status) {
    case 401: return "授权已失效";
    case 403: return "无权访问";
    case 409: return "已有配对请求，请稍后重试";
    case 410: return "配对码已过期";
    case 429: return "请求过于频繁，请稍后重试";
    default: return "本机服务暂不可用";
  }
}
export class Viewer {
  private readonly controller = new AbortController();
  private readonly cache = new DocumentCache();
  private token?: string;
  private committed?: Committed;
  private initial = true;
  private busy = false;
  private attempt?: AbortController;
  constructor(private readonly update: (view: View) => void) {
    window.addEventListener("offline", () => this.attempt?.abort(), {signal:this.controller.signal});
  }
  private get signal() { return this.controller.signal; }
  private show(view: View) { if (!this.signal.aborted) this.update(view); }

  async pair() {
    if (this.busy || this.token) return;
    this.busy = true;
    this.show({status:"正在申请配对",pairing:true});
    try {
      const nonce = Array.from(crypto.getRandomValues(new Uint8Array(32)), b => b.toString(16).padStart(2,"0")).join("");
      const post = (path: string) => request("auth/pairing/" + path,this.signal,{
        method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({nonce}),
      });
      const { data } = await (await post("request")).json();
      if (typeof data?.code !== "string" || !data.code) throw new Error();
      this.show({status:"等待终端确认",pairing:true,code:data.code});
      let claimDelay = 100;
      for (;;) {
        await delay(claimDelay,this.signal);
        const response = await post("claim");
        if (response.status === 202) {
          claimDelay = Math.min(claimDelay * 2, 1000);
          continue;
        }
        const { data: claim } = await response.json();
        if (typeof claim?.token !== "string" || !claim.token) throw new Error();
        this.token = claim.token;
        break;
      }
      this.show({status:"正在读取项目",pairing:true});
      await this.cache.open();
    } catch (e) {
      this.token = undefined;
      this.show({status:e instanceof HttpError ? message(e.status) : "配对或本机缓存不可用"});
      this.busy = false;
      return;
    }
    this.busy = false;
    await this.follow();
  }

  private async read(signal = this.signal) {
    const r = await request(overview,signal,{headers:{Authorization:"Bearer " + this.token}});
    return snapshot(await r.json());
  }

  private async reportRead(sessionId:string, revision:number|undefined, navigation:AbortSignal) {
    if (!this.committed || !this.token || !this.attempt) throw new Error();
    // Keep the credential within this client. Session IDs are single path segments.
    if (!/^[A-Za-z0-9_-]+$/.test(sessionId)) throw new Error();
    const scope = this.committed.snapshot;
    const signal = AbortSignal.any([navigation,this.signal,this.attempt.signal]);
    const path = "sessions/" + encodeURIComponent(sessionId) + (revision === undefined ? "" : "/report?revision=" + revision);
    try {
      const response = await request(path,signal,{headers:{Authorization:"Bearer " + this.token}});
      const result:unknown = await response.json();
      signal.throwIfAborted();
      return reportData(result,scope);
    } catch (error) {
      signal.throwIfAborted();
      if (error instanceof HttpError && (error.status === 401 || error.status === 403)) {
        this.show({status:message(error.status)});
        this.dispose();
      }
      throw error;
    }
  }

  async sessionDetail(sessionId:string, signal:AbortSignal) {
    const data = await this.reportRead(sessionId,undefined,signal);
    return sessionDetail(data.session,sessionId);
  }

  async sealedReport(sessionId:string, revision:RevisionSelection, signal:AbortSignal) {
    const data = await this.reportRead(sessionId,revision.revision,signal);
    return sealedReport(data.report,sessionId,revision);
  }

  private async install(state: Committed["snapshot"], cursor: string) {
    const committed = await this.cache.commit(state,cursor);
    this.signal.throwIfAborted();
    this.committed = committed;
  }

  async follow() {
    if (this.busy || !this.token) return;
    this.busy = true;
    let failures = 0;
    try {
      while (!this.signal.aborted) {
        try {
          if (!this.committed) {
            const state = await this.read();
            await this.install(state,state.data.watermark);
            this.initial = true;
          }
          const entry = this.committed!;
          const headers: Record<string,string> = {
            Authorization:"Bearer " + this.token, Accept:"text/event-stream",
            "X-VSS-Data-Generation":entry.snapshot.data_generation,
            "X-VSS-Scope-Binding":entry.snapshot.data.scope_binding,
          };
          if (!navigator.onLine) throw new Error("浏览器已离线");
          this.attempt = new AbortController();
          const signal = AbortSignal.any([this.signal,this.attempt.signal]);
          const path = this.initial ? stream + "?after=" + entry.cursor : stream;
          if (!this.initial) headers["Last-Event-ID"] = entry.cursor;
          this.initial = false;
          this.show({status:"正在连接",record:entry});
          const r = await request(path,signal,{headers});
          if (!r.body || !r.headers.get("content-type")?.startsWith("text/event-stream")) throw new Error();
          this.show({status:"实时连接",record:entry});
          const connected = Date.now();
          for await (const frame of frames(r.body)) {
            const old = this.committed!;
            const next = action(frame,old.cursor);
            if (next === "skip") continue;
            if (next === "cursor") await this.install(old.snapshot,frame.id);
            else {
              const fresh = reconcile(old.snapshot,await this.read(signal),frame.id);
              await this.install(fresh,fresh.data.watermark);
            }
            signal.throwIfAborted();
            failures = 0;
            this.show({status:"实时连接",record:this.committed});
          }
          if (Date.now()-connected > 30000) failures = 0;
          throw new Error("实时流已关闭");
        } catch (e) {
          this.attempt?.abort();
          this.attempt = undefined;
          if (this.signal.aborted) return;
          if (e instanceof HttpError && [401,403,410].includes(e.status)) {
            const revoked = e.status !== 410;
            this.committed = undefined;
            if (revoked) this.token = undefined;
            this.show({status:revoked ? message(e.status) : "重新同步中",pairing:!revoked});
            if (revoked) { this.cache.dispose(); return; }
            await this.cache.clear();
          }
          failures++;
          if (failures >= 10) {
            this.show({status:"自动重连已暂停",record:this.committed,retry:true});
            return;
          }
          if (!(e instanceof HttpError && e.status === 410))
            this.show({status:"连接中断，正在重试",record:this.committed,pairing:!this.committed});
          await delay(Math.min(30000,1000 * 2 ** (failures-1)) * (0.85 + Math.random()*0.15),this.signal);
        }
      }
    } catch {
      this.token = undefined;
      this.committed = undefined;
      this.cache.dispose();
      this.show({status:"本机缓存不可用"});
    } finally { this.busy = false; }
  }

  dispose() {
    this.controller.abort();
    this.token = undefined;
    this.committed = undefined;
    this.cache.dispose();
  }
}
