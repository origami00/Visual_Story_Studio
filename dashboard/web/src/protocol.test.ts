import { describe, expect, it } from "vitest";
import { action, currentChecks, frames, type Frame, HttpError, reconcile, sequence, snapshot } from "./protocol";

const head = "9007199254740993";
const fixture = () => ({
  instance_id:"test-instance",environment:"Development",schema_version:1,observed_at:"2026-01-01T00:00:00Z",
  project_id:"alpha",data_generation:"g",snapshot_watermark:head,
  data:{projection_version:1,watermark:head,initial_cursor:head,retention_floor:"0",scope_binding:"s",
    data_generation:"g",project:{project_id:"alpha",name:"Alpha",repository_id:"r"},tasks:[],sessions:[],evidence:[]},
});

describe("committed ROUND snapshot and replay",() => {
  it.each(["01","-1","1.1","9223372036854775808",1,null])("rejects invalid SQLite cursors %j",v => {
    expect(() => sequence(v)).toThrow();
  });
  it("preserves a full-width snapshot watermark and verifies the envelope",() => {
    const s = fixture(); expect(snapshot(s).data.watermark).toBe(head);
    s.data.initial_cursor = "0"; expect(() => snapshot(s)).toThrow();
  });
  it("rejects missing evidence rather than rendering an empty record set",() => {
    expect(() => snapshot({...fixture(),data:{...fixture().data,evidence:null}})).toThrow();
  });
  it("parses comments, fragmented UTF-8, CRLF and cursorless resync",async () => {
    const bytes = new TextEncoder().encode(": 保活\r\n\r\nevent: cursor\r\nid: 8\r\ndata: {\"watermark\":\"8\"}\r\n\r\nevent: resync_required\ndata: {}\n\n");
    const body = new ReadableStream<Uint8Array>({start(c){for (const b of bytes) c.enqueue(Uint8Array.of(b)); c.close();}});
    const result: Frame[] = []; for await (const frame of frames(body)) result.push(frame);
    expect(result).toHaveLength(2);
    expect(action(result[0],"7")).toBe("cursor");
    expect(() => action(result[1],"8")).toThrow(HttpError);
  });
  it.each([
    "task.updated", "agent.started", "agent.task_started", "project.updated", "git.working_tree_changed",
    "test.succeeded", "test.failed", "build.succeeded", "build.failed",
  ])("refreshes %s across gaps and drops committed duplicates", name => {
    const frame = {name,id:head,data:JSON.stringify({sequence_number:head})};
    expect(action(frame,"5")).toBe("refresh"); expect(action(frame,head)).toBe("skip");
    expect(() => action({...frame,id:"5"},"0")).toThrow();
  });
  it("rejects unrecognized evidence events even at a committed cursor",() => {
    const frame = {name:"test.unknown",id:head,data:JSON.stringify({sequence_number:head})};
    expect(() => action(frame,"5")).toThrow();
    expect(() => action(frame,head)).toThrow();
  });
  it("requires a fresh snapshot at or beyond the event with identical binding",() => {
    const s = snapshot(fixture());
    expect(reconcile(s,s,head)).toBe(s);
    expect(() => reconcile(s,s,"9007199254740994")).toThrow();
    expect(() => reconcile(s,{...s,data:{...s.data,scope_binding:"z"}},head)).toThrow(HttpError);
  });
});

describe("GitHub round projection", () => {
  const sha = "a".repeat(40);
  const row = { task_uuid:"task",development_session_id:"round",repository:"owner/repo",pull_number:12,
    pr:{head_sha:sha,base_branch:"main",state:"open",updated_at:"2026-01-01T00:00:00Z"},ci:"success",
    checks:[{name:"build",app_id:null,state:"success"}],sync_status:"fresh",last_attempt_at:1,
    last_success_at:1,last_success_head:sha,issue:null,next_sync_at:86460,fresh_until:60 } as const;
  const read = (value:unknown) => snapshot({...fixture(),data:{...fixture().data,github_pull_requests:value}}).data.github_pull_requests;
  it("accepts older projections without PR records", () => expect(snapshot(fixture()).data.github_pull_requests).toEqual([]));
  it.each([null,[{...row,repository:"host/../repo"}],[{...row,repository:"host/.."}],
    [{...row,pull_number:0}],[{...row,pr:{...row.pr,head_sha:"abc"}}],[{...row,next_sync_at:1e18}],[{...row,fresh_until:-1}],
    [{...row,checks:[{name:"x",app_id:null,state:"green"}]}]].map(value => ({value})))("rejects malformed projections", ({value}) => {
    expect(() => read(value)).toThrow();
  });
  it("requires live same-head completed collection for current checks", () => {
    expect(currentChecks(read([row])[0],true,59)).toBe(true);
    expect(currentChecks(read([row])[0],false,59)).toBe(false);
    expect(currentChecks(read([row])[0],true,60)).toBe(false);
    expect(currentChecks(read([row])[0],true,61)).toBe(false);
    for (const patch of [{fresh_until:undefined},{fresh_until:null},{sync_status:"never"},{sync_status:"stale"},{sync_status:"syncing"},{ci:"unknown"},
      {issue:"offline"},{last_success_head:"b".repeat(40)},{last_success_at:null},{pr:null}]) {
      expect(currentChecks(read([{...row,...patch}])[0],true,59)).toBe(false);
    }
    expect(currentChecks(read([{...row,ci:"failure"}])[0],true,59)).toBe(true);
  });
});
