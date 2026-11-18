import { describe, expect, it } from "vitest";
import { action, frames, type Frame, HttpError, reconcile, sequence, snapshot } from "./protocol";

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
