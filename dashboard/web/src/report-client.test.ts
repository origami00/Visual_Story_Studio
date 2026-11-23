import { afterEach, expect, it, vi } from "vitest";
import { Viewer, type View } from "./client";
import type { Snapshot } from "./protocol";

vi.mock("./cache",() => ({
  DocumentCache:class {
    async open() {}
    async commit(snapshot:Snapshot,cursor:string) { return {cache_id:"doc",snapshot,cursor}; }
    dispose() {}
  },
}));
afterEach(() => { vi.unstubAllGlobals(); vi.useRealTimers(); });

async function pairedReportReader() {
  vi.useFakeTimers();
  vi.stubGlobal("window",new EventTarget());
  vi.stubGlobal("navigator",{onLine:true});
  const scope = {instance_id:"instance",environment:"Development",project_id:"project",data_generation:"g",schema_version:1};
  const snapshot = {...scope,observed_at:"2026-11-18T00:00:00Z",snapshot_watermark:"0",
    data:{project:{project_id:"project",name:"Project",repository_id:"repo"},data_generation:"g",scope_binding:"s",
      watermark:"0",initial_cursor:"0",retention_floor:"0",projection_version:1,tasks:[],sessions:[],evidence:[]}};
  const reports: {path:string;init:RequestInit;resolve:(r:Response)=>void}[] = [];
  vi.stubGlobal("fetch",async (path:string,init:RequestInit) => {
    if (path.endsWith("pairing/request")) return Response.json({data:{code:"local-code"}});
    if (path.endsWith("pairing/claim")) return Response.json({data:{token:"memory-only"}});
    if (path.includes("project/overview")) return Response.json(snapshot);
    if (path.includes("events/stream")) return new Response(new ReadableStream({
      start(c) { init.signal!.addEventListener("abort",() => c.error(init.signal!.reason),{once:true}); },
    }),{headers:{"Content-Type":"text/event-stream"}});
    return new Promise<Response>(resolve => reports.push({path,init,resolve}));
  });
  const updates:View[] = [], viewer = new Viewer(view => updates.push(view));
  const following = viewer.pair();
  await vi.advanceTimersByTimeAsync(1001);
  expect(updates.at(-1)?.status).toBe("实时连接");
  return {scope,reports,updates,viewer,following};
}

it("discards a late successful registration response after switching rounds",async () => {
  const {scope,reports,viewer,following} = await pairedReportReader();
  const registered = {agent_session_id:"20000000-0000-4000-8000-000000000001",agent_id:"B01"};
  const reply = (id:string,agent_sessions:typeof registered[]) => Response.json({...scope,data:{session:{
    session:{session_id:id,session_number:"1",session_status:"done",started_at:"2026-11-18",latest_revision:0},
    task_uuids:[],revisions:[],agent_sessions,
  }}});
  try {
    const previous = new AbortController();
    const old = viewer.sessionDetail("old",previous.signal).catch(error => error);
    previous.abort();
    const selected = viewer.sessionDetail("new",new AbortController().signal);
    reports[1].resolve(reply("new",[]));
    expect((await selected).agent_sessions).toEqual([]);
    reports[0].resolve(reply("old",[registered]));
    expect(await old).toHaveProperty("name","AbortError");
  } finally {
    viewer.dispose();
    await following;
  }
});

it.each([401,403])("cancels navigation and simultaneous reads on report authorization error %s",async status => {
  const {reports,updates,viewer,following} = await pairedReportReader();
  const oldNavigation = new AbortController();
  const oldResult = viewer.sessionDetail("old",oldNavigation.signal).catch(e => e);
  oldNavigation.abort();
  // A delayed response from a cancelled route cannot update the current view.
  reports[0].resolve(new Response(null,{status}));
  expect(await oldResult).toHaveProperty("name","AbortError");
  expect(updates.at(-1)?.status).toBe("实时连接");

  const navigation = new AbortController();
  const selected = viewer.sealedReport("new",{report_id:"id",revision:1,cutoff_sequence:"1",content_hash:"b".repeat(64)},navigation.signal).catch(e=>e);
  const concurrent = viewer.sessionDetail("new",navigation.signal).catch(e=>e);
  expect(reports[1].path).toBe("/api/v1/sessions/new/report?revision=1");
  expect(reports[1].init).toMatchObject({mode:"same-origin",redirect:"error",cache:"no-store",credentials:"omit",
    headers:{Authorization:"Bearer memory-only"}});
  expect(reports[1].init.method ?? "GET").toBe("GET");
  reports[1].resolve(new Response(null,{status}));
  expect(await selected).toHaveProperty("status",status);
  expect(updates.at(-1)).toEqual({status:status === 401 ? "授权已失效" : "无权访问"});
  expect(reports[2].init.signal!.aborted).toBe(true);
  reports[2].resolve(Response.json({data:{}}));
  expect(await concurrent).toHaveProperty("name","AbortError");
  await following;
  expect(JSON.stringify(updates)).not.toContain("memory-only");
});

it("polls promptly, backs off while awaiting approval, and stops on disposal", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("window", new EventTarget());
  const began = Date.now();
  const claims: number[] = [];
  vi.stubGlobal("fetch", async (path: string) => {
    if (path.endsWith("pairing/request")) return Response.json({ data: { code: "local-code" } });
    if (!path.endsWith("pairing/claim")) throw new Error("Unexpected request before approval");
    claims.push(Date.now() - began);
    return new Response(null, { status: 202 });
  });

  const viewer = new Viewer(() => {});
  const pairing = viewer.pair();
  try {
    await vi.advanceTimersByTimeAsync(99);
    expect(claims).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(claims).toEqual([100]);
    await vi.advanceTimersByTimeAsync(2400);
    expect(claims).toEqual([100, 300, 700, 1500, 2500]);
  } finally {
    viewer.dispose();
    await pairing;
  }
  await vi.advanceTimersByTimeAsync(5000);
  expect(claims).toHaveLength(5);
});
