import { useCallback, useEffect, useState } from "react";
import type { Viewer } from "./client";
import { HttpError, type Session, type Task } from "./protocol";
import { entryKinds, revisionNumber, sameRevision, UnsupportedReport, type SealedReport, type RevisionRef, type SessionDetail } from "./reports";

type Reader<T> = (signal:AbortSignal) => Promise<T>;
function useRead<T>(load:Reader<T>, live:boolean, refresh?:string) {
  const [result,setResult] = useState<{load:Reader<T>; data?:T; error?:string}>();
  useEffect(() => {
    if (!live) { setResult(undefined); return; }
    const control = new AbortController();
    load(control.signal).then(data => {
      if (!control.signal.aborted) setResult({load,data});
    }).catch(error => {
      if (control.signal.aborted) return;
      let message = "读取失败，请重试。";
      if (error instanceof UnsupportedReport || (error instanceof HttpError && error.status === 422))
        message = "报告格式不受支持或记录不完整。";
      else if (error instanceof HttpError && error.status === 404)
        message = "找不到本轮记录。";
      setResult({load,error:message});
    });
    return () => control.abort();
  },[load,live,refresh]);
  return live && result?.load === load ? result : undefined;
}

export function ReportContent({report}:{report:SealedReport}) {
  const sourceIndex = new Map(report.sources.map((source,i) => [source.id,`report-source-${i}`]));
  return <article className="sealed-report" data-testid="sealed-report" data-revision={report.revision}>
    <h3>已封存 · 修订 {report.revision}</h3>
    <dl className="report-meta">
      <div><dt>报告 ID</dt><dd><code>{report.report_id}</code></dd></div>
      <div><dt>截止事件序号</dt><dd data-testid="report-cutoff">{report.cutoff_sequence}</dd></div>
      <div><dt>内容哈希（SHA-256）</dt><dd><code data-testid="report-hash">{report.content_hash}</code></dd></div>
    </dl>
    {report.sections.map(section => <section key={section.code} data-section={section.code}>
      <h4>{section.code} · {section.title}</h4>
      <ul>{section.entries.map((entry,index) => <li key={index} data-kind={entry.kind}>
        <span className="entry-kind">{entryKinds[entry.kind]}</span> {entry.text}
        <div className="entry-refs"><span>截止序号 {entry.cutoff_sequence}</span>
          {entry.source_ids.map((id,i) => <a key={i} href={"#" + sourceIndex.get(id)}>{id}</a>)}</div>
      </li>)}</ul>
    </section>)}
    <section id="report-gaps"><h4>覆盖缺口</h4>
      {report.gaps.length ? <ul>{report.gaps.map((gap,i) => <li key={i}>{gap}</li>)}</ul> : <p>本修订未列出覆盖缺口。</p>}</section>
    <section id="report-sources"><h4>本修订的来源索引</h4>
      {report.sources.length ? <ul>{report.sources.map(source =>
        <li key={source.id} id={sourceIndex.get(source.id)} tabIndex={-1} data-source-id={source.id}>
          <strong>{source.label}</strong>{source.kind} · <code>{source.id}</code>
        </li>)}</ul> : <p>本修订没有来源记录。</p>}</section>
  </article>;
}

export function AgentSessionRegistrations({sessions}:{sessions:SessionDetail["agent_sessions"]}) {
  if (!sessions) return <>服务未提供本轮的执行会话登记信息。</>;
  if (!sessions.length) return <>本轮尚无执行会话登记记录。</>;
  return <ul>{sessions.map(({agent_session_id,agent_id}) =>
    <li key={agent_session_id}>岗位 <code>{agent_id}</code> · 执行会话 ID <code>{agent_session_id}</code></li>
  )}</ul>;
}

function ReadMessage({error,retry}:{error?:string;retry:()=>void}) {
  return <p role="status" className="report-message">{error ?? "正在读取…"}
    {error && <button type="button" onClick={retry}>重新读取</button>}</p>;
}

function ReportRevision({viewer,sessionId,revision,reference,seriesId,pins}:{
  viewer:Viewer; sessionId:string; revision:number; reference?:RevisionRef; seriesId?:string; pins:Map<number,RevisionRef>;
}) {
  const {report_id,content_hash,cutoff_sequence} = reference ?? {};
  const [attempt,retry] = useState(0);
  const load = useCallback(async (signal:AbortSignal) => {
    const indexed = report_id && content_hash && cutoff_sequence ? {report_id,revision,content_hash,cutoff_sequence} : undefined;
    const pinned = pins.get(revision);
    if (pinned && ((indexed && !sameRevision(indexed,pinned)) || (seriesId && seriesId !== pinned.report_id)))
      throw new UnsupportedReport();
    const report = await viewer.sealedReport(sessionId,indexed ?? pinned ?? {revision,report_id:seriesId},signal);
    signal.throwIfAborted();
    pins.set(revision,{revision,report_id:report.report_id,content_hash:report.content_hash,cutoff_sequence:report.cutoff_sequence});
    return report;
  },[viewer,sessionId,report_id,revision,content_hash,cutoff_sequence,seriesId,pins]);
  const result = useRead(load,true,String(attempt));
  return result?.data ? <ReportContent report={result.data}/> : <ReadMessage error={result?.error} retry={() => retry(n=>n+1)}/>;
}

type HistoryProps = {
  viewer:Viewer; live:boolean; watermark:string; tasks:Task[]; selectTask:(id:string)=>void;
};
const roundStatus:Record<string,string> = {in_progress:"进行中",review:"评审中",blocked:"受阻",done:"已结束"};
function SessionReport({viewer,live,watermark,tasks,selectTask,sessionId,pinSession}:HistoryProps & {
  sessionId:string; pinSession:()=>void;
}) {
  const [revision,setRevision] = useState("latest");
  const [input,setInput] = useState("");
  const [pins] = useState(() => new Map<number,RevisionRef>());
  const [attempt,retry] = useState(0);
  const load = useCallback((signal:AbortSignal) => viewer.sessionDetail(sessionId,signal),[viewer,sessionId]);
  const result = useRead(load,live,watermark + "/" + attempt);
  if (!live) return <p role="status">重新连接后可查看轮次报告。</p>;
  const detail = result?.data;
  if (!detail) return <ReadMessage error={result?.error} retry={() => retry(n=>n+1)}/>;
  const reference = revision === "latest" ? detail.revisions[0] : detail.revisions.find(r => String(r.revision) === revision);
  const latest = detail.session.latest_revision;
  const recentId = detail.revisions[0]?.report_id;
  const seriesId = detail.revisions.every(r => r.report_id === recentId) ? recentId : undefined;
  const chosen = revision === "latest" ? latest : revisionNumber(revision,latest);
  const requested = revisionNumber(input,latest);
  const choose = (value:string) => {
    if (value !== "latest") pinSession();
    setRevision(value);
  };
  const taskMap = new Map(tasks.map(t => [t.task_uuid,t]));
  return <>
    <dl className="report-meta">
      <div><dt>开发轮次</dt><dd>第 {detail.session.session_number} 轮</dd></div>
      <div><dt>轮次状态</dt><dd>{roundStatus[detail.session.session_status] ?? "未知"}
        {detail.session.session_status === "done" && " · 任务验收状态见关联任务详情"}</dd></div>
      <div><dt>会话 ID</dt><dd><code>{sessionId}</code></dd></div>
      <div><dt>关联任务</dt><dd>{detail.task_uuids.length ? <ul>{detail.task_uuids.map(id => {
        const task = taskMap.get(id);
        return <li key={id}>{task ? <a href="#task-detail" onClick={() => selectTask(id)}>{task.task_id} · {task.title}</a> : <code>{id}</code>}</li>;
      })}</ul> : "未记录关联任务"}</dd></div>
      <div><dt>本轮执行会话登记</dt><dd><AgentSessionRegistrations sessions={detail.agent_sessions}/></dd></div>
    </dl>
    {detail.revisions.length ? <>
      <label htmlFor="report-revision">报告修订</label>
      <select id="report-revision" value={revision} onChange={e => choose(e.target.value)}>
        <option value="latest">跟随最新修订</option>
        {chosen && !reference ? <option value={chosen}>修订 {chosen}</option> : null}
        {detail.revisions.map(r => <option value={r.revision} key={r.revision}>修订 {r.revision}</option>)}
      </select>
      {latest > detail.revisions.length && <form className="revision-lookup" onSubmit={e => {
        e.preventDefault();
        if (requested !== undefined) choose(String(requested));
      }}>
        <label htmlFor="report-revision-number">按修订号查看（1–{latest}）</label>
        <input id="report-revision-number" inputMode="numeric" type="text" maxLength={10}
          value={input} onChange={e => setInput(e.target.value)}/>
        <button type="submit" disabled={requested === undefined}>查看修订</button>
      </form>}
      {chosen ? <ReportRevision viewer={viewer} sessionId={sessionId} revision={chosen} reference={reference} seriesId={seriesId} pins={pins}/> :
        <p role="status">找不到指定修订。</p>}
    </> : <p className="report-message">本轮尚无已封存报告。</p>}
  </>;
}

export function RoundReports(props:HistoryProps & {
  sessions:Session[]; current?:Session; selected:string; select:(id:string)=>void;
}) {
  const {sessions,current,selected,select} = props;
  // The authenticated full overview supplies the complete history in ascending session-number order.
  const sessionId = selected || (current ?? sessions.at(-1))?.session_id;
  return <section id="round-report" aria-labelledby="round-report-title">
    <div className="section-head"><h2 id="round-report-title">轮次报告</h2></div>
    {sessions.length ? <>
      <label htmlFor="report-session">开发轮次</label>
      <select id="report-session" value={selected} onChange={e => select(e.target.value)}>
        <option value="">跟随当前轮次{!current && "（最近一轮）"}</option>
        {[...sessions].reverse().map(s => <option key={s.session_id} value={s.session_id}>第 {s.session_number} 轮</option>)}
      </select>
      {sessionId && <SessionReport key={sessionId} {...props} sessionId={sessionId} pinSession={() => select(sessionId)}/>}
    </> : <p className="empty">暂无可查看报告的开发轮次。</p>}
  </section>;
}
