import { sequence, type Session, type Snapshot } from "./protocol";

export interface RevisionRef {
  report_id: string;
  revision: number;
  cutoff_sequence: string;
  content_hash: string;
}
export type RevisionSelection = RevisionRef | { revision:number; report_id?:string };
export interface SessionDetail {
  session: Session & { latest_revision: number };
  task_uuids: string[];
  revisions: RevisionRef[];
  agent_sessions?: {agent_session_id:string; agent_id:string}[];
}
export const entryKinds = {fact:"事实", declaration:"声明", gap:"覆盖缺口", suggestion:"建议"} as const;
export interface SealedReport extends RevisionRef {
  session_id: string;
  sections: {
    code: string;
    title: string;
    entries: {kind:keyof typeof entryKinds; text:string; source_ids:string[]; cutoff_sequence:string}[];
  }[];
  sources: {id:string; kind:string; label:string}[];
  gaps: string[];
}

export class UnsupportedReport extends Error {}
function invalid(): never { throw new UnsupportedReport(); }
function record(value:unknown): Record<string,unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) invalid();
  return value as Record<string,unknown>;
}
function list(value:unknown): unknown[] { return Array.isArray(value) ? value : invalid(); }
function text(value:unknown) { return typeof value === "string" && value.length > 0 ? value : invalid(); }
function strings(value:unknown) { return list(value).map(text); }
function serial(value:unknown) {
  const raw = text(value);
  try { sequence(raw); } catch { invalid(); }
  return raw;
}
function version(value:unknown) {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > 0xffffffff) invalid();
  return value;
}
function ref(row:Record<string,unknown>):RevisionRef {
  const revision = version(row.revision), content_hash = text(row.content_hash), report_id = text(row.report_id);
  if (!revision || !/^[0-9a-f]{64}$/.test(content_hash) || !/^[A-Za-z0-9_.:-]{1,256}$/.test(report_id)) invalid();
  return {revision,content_hash,report_id,cutoff_sequence:serial(row.cutoff_sequence)};
}
export function reportData(value:unknown, scope:Snapshot) {
  const envelope = record(value);
  if (envelope.schema_version !== 1 || envelope.instance_id !== scope.instance_id ||
      envelope.environment !== scope.environment || envelope.project_id !== scope.project_id ||
      envelope.data_generation !== scope.data_generation) invalid();
  return record(envelope.data);
}
function agentSessions(value:unknown) {
  const rows = list(value);
  if (rows.length > 1000) invalid();
  const seen = new Set<string>();
  return rows.map(item => {
    const row = record(item);
    const agent_session_id = text(row.agent_session_id), agent_id = text(row.agent_id);
    if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(agent_session_id) ||
        agent_id.length > 256 || agent_id === "." || agent_id === ".." || /[^A-Za-z0-9_.:-]/.test(agent_id) ||
        seen.has(agent_session_id)) invalid();
    seen.add(agent_session_id);
    return {agent_session_id,agent_id};
  });
}
export function sessionDetail(value:unknown, expectedId:string): SessionDetail {
  const detail = record(value), row = record(detail.session);
  const revisions = list(detail.revisions).map(item => ref(record(item))).sort((a,b) => b.revision - a.revision);
  const latest_revision = version(row.latest_revision);
  if (row.session_id !== expectedId || latest_revision !== (revisions[0]?.revision ?? 0) ||
      new Set(revisions.map(r => r.revision)).size !== revisions.length) invalid();
  return {session:{session_id:expectedId,session_number:serial(row.session_number),
    session_status:text(row.session_status),started_at:text(row.started_at),latest_revision},
    revisions,task_uuids:strings(detail.task_uuids),
    agent_sessions:Object.hasOwn(detail,"agent_sessions") ? agentSessions(detail.agent_sessions) : undefined};
}
export function revisionNumber(input:string, latest:number):number|undefined {
  if (!/^[1-9][0-9]{0,9}$/.test(input)) return;
  const n = Number(input);
  return n <= latest ? n : undefined;
}
export function sameRevision(a:RevisionRef, b:RevisionRef) {
  return a.report_id === b.report_id && a.revision === b.revision &&
    a.content_hash === b.content_hash && a.cutoff_sequence === b.cutoff_sequence;
}
export function sealedReport(value:unknown, sessionId:string, expected:RevisionSelection): SealedReport {
  const row = record(value), actual = ref(row);
  if (row.session_id !== sessionId || actual.revision !== expected.revision ||
      (expected.report_id !== undefined && actual.report_id !== expected.report_id) ||
      ("content_hash" in expected && !sameRevision(actual,expected))) invalid();
  const sources = list(row.sources).map(item => {
    const source = record(item);
    return {id:text(source.id),kind:text(source.kind),label:text(source.label)};
  });
  const known = new Set(sources.map(s => s.id));
  if (known.size !== sources.length) invalid();
  const sections = list(row.sections).map(item => {
    const section = record(item);
    const entries = list(section.entries).map(item => {
      const entry = record(item), kind = text(entry.kind), source_ids = strings(entry.source_ids);
      const cutoff_sequence = serial(entry.cutoff_sequence);
      if (!Object.hasOwn(entryKinds,kind) || source_ids.some(id => !known.has(id)) ||
          sequence(cutoff_sequence) > sequence(actual.cutoff_sequence)) invalid();
      return {kind:kind as keyof typeof entryKinds,text:text(entry.text),source_ids,cutoff_sequence};
    });
    if (!entries.length) invalid();
    return {code:text(section.code),title:text(section.title),entries};
  });
  sections.sort((a,b) => a.code.localeCompare(b.code));
  if (sections.map(s => s.code).join("|") !== "A|B|C|D|E|F|G") invalid();
  return {...actual,session_id:sessionId,sections,sources,gaps:strings(row.gaps)};
}
