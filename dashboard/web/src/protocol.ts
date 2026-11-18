export type Task = {
  task_uuid: string; task_id: string; title: string; status: string; row_version: string;
  last_event_sequence: string | null; parent_task_uuid: string | null;
  owner_agent_uuid: string | null; reviewer_agent_uuid: string | null; archived_at: string | null;
};
export type Session = { session_id: string; session_number: string; session_status: string; started_at: string };
export type Evidence = { evidence_id: string; kind: string; trust_level: string; captured_at: string; exit_code: number | null };
export type Snapshot = {
  environment: string; project_id: string; instance_id: string; observed_at: string;
  data_generation: string; snapshot_watermark: string;
  data: {
    project: { project_id: string; name: string; repository_id: string };
    watermark: string; initial_cursor: string; retention_floor: string; data_generation: string; scope_binding: string;
    tasks: Task[]; sessions: Session[]; evidence: Evidence[];
  };
};

export class HttpError extends Error {
  constructor(readonly status: number) { super(String(status)); }
}

export function sequence(value: unknown): bigint {
  if (typeof value !== "string" || !/^(0|[1-9][0-9]{0,18})$/.test(value) || BigInt(value) > 9223372036854775807n)
    throw new Error("游标无效");
  return BigInt(value);
}
function object(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error("数据结构无效");
  return value as Record<string, unknown>;
}
function strings(row: Record<string, unknown>, keys: string[]) {
  for (const key of keys) if (typeof row[key] !== "string") throw new Error("快照字段无效");
}
function rows(value: unknown, keys: string[], check: (row: Record<string, unknown>) => void) {
  if (!Array.isArray(value)) throw new Error("快照集合无效");
  for (const item of value) { const row = object(item); strings(row, keys); check(row); }
}

export function snapshot(value: unknown): Snapshot {
  const env = object(value), d = object(env.data), project = object(d.project);
  strings(env, ["environment","project_id","instance_id","observed_at","data_generation"]);
  strings(d, ["scope_binding","data_generation"]);
  strings(project, ["project_id","name","repository_id"]);
  const head = sequence(d.watermark);
  if (env.schema_version !== 1 || d.projection_version !== 1 || !d.scope_binding || !d.data_generation ||
      d.watermark !== d.initial_cursor || d.watermark !== env.snapshot_watermark || sequence(d.retention_floor) > head ||
      env.data_generation !== d.data_generation || env.project_id !== project.project_id) throw new Error("快照绑定无效");
  rows(d.tasks, ["task_uuid","task_id","title","status"], row => {
    sequence(row.row_version);
    if (row.last_event_sequence !== null && sequence(row.last_event_sequence) > head) throw new Error("任务序号无效");
    for (const key of ["parent_task_uuid","owner_agent_uuid","reviewer_agent_uuid","archived_at"])
      if (row[key] !== null && typeof row[key] !== "string") throw new Error("任务详情无效");
  });
  rows(d.sessions, ["session_id","session_status","started_at"], row => { sequence(row.session_number); });
  rows(d.evidence, ["evidence_id","kind","trust_level","captured_at"], row => {
    if (row.exit_code !== null && !Number.isSafeInteger(row.exit_code)) throw new Error("证据退出码无效");
  });
  return value as Snapshot;
}

export function sameScope(a: Snapshot, b: Snapshot) {
  return a.environment === b.environment && a.project_id === b.project_id && a.instance_id === b.instance_id &&
    a.data_generation === b.data_generation && a.data.scope_binding === b.data.scope_binding;
}

export type Frame = { name: string; id: string; data: string };
export async function* frames(body: ReadableStream<Uint8Array>) {
  const reader = body.getReader(), decoder = new TextDecoder("utf-8", {fatal:true});
  let buffer = "";
  try {
    for (;;) {
      const {done,value} = await reader.read();
      if (done) return;
      buffer += decoder.decode(value, {stream:true});
      let end: RegExpExecArray | null;
      while ((end = /\r?\n\r?\n/.exec(buffer))) {
        if (end.index > 1024 * 1024) throw new Error("事件过长");
        const block = buffer.slice(0,end.index);
        buffer = buffer.slice(end.index + end[0].length);
        let name = "", id = ""; const data: string[] = [];
        for (const line of block.split(/\r?\n/)) {
          const match = /^(event|id|data): ?(.*)$/.exec(line);
          if (!match) continue;
          if (match[1] === "event") name = match[2];
          if (match[1] === "id") id = match[2];
          if (match[1] === "data") data.push(match[2]);
        }
        if (name || data.length) yield {name,id,data:data.join("\n")};
      }
      if (buffer.length > 1024 * 1024) throw new Error("事件过长");
    }
  } finally { try { await reader.cancel(); } finally { reader.releaseLock(); } }
}
const refreshEvents = new Set([
  "task.updated", "agent.started", "agent.task_started", "project.updated", "git.working_tree_changed",
  "test.succeeded", "test.failed", "build.succeeded", "build.failed",
]);

export function action(frame: Frame, cursor: string) {
  if (frame.name === "resync_required") throw new HttpError(410);
  const n = sequence(frame.id), data = object(JSON.parse(frame.data));
  if (frame.name === "cursor" ? data.watermark !== frame.id :
      !refreshEvents.has(frame.name) || data.sequence_number !== frame.id)
    throw new Error("实时事件无效");
  if (n <= sequence(cursor)) return "skip";
  return frame.name === "cursor" ? "cursor" : "refresh";
}
export function reconcile(previous: Snapshot, fresh: Snapshot, id: string) {
  if (!sameScope(previous, fresh)) throw new HttpError(410);
  if (sequence(fresh.data.watermark) < sequence(id)) throw new Error("等待一致快照");
  return fresh;
}
