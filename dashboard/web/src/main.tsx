import { useEffect, useRef, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { Viewer, type View } from "./client";
import type { Session, Task } from "./protocol";
import "./style.css";

const states: Record<string,string> = {
  proposed:"已提议",ready:"就绪",in_progress:"进行中",blocked:"受阻",review:"评审中",
  validation:"验证中",accepted:"已验收",done:"已完成",deferred:"已推迟",
};
const environments: Record<string,string> = {development:"开发",staging:"预发布",production:"生产"};
function Status({value}:{value:string}) {
  return <span className="tag" data-status={value}>{states[value] ?? value}</span>;
}
function Time({value}:{value:string}) {
  const d = new Date(value);
  return <time dateTime={value} title={value}>{Number.isNaN(d.valueOf()) ? value : d.toLocaleString("zh-CN",{hour12:false})}</time>;
}
function Field({label,children}:{label:string;children:ReactNode}) {
  return <div><dt>{label}</dt><dd>{children ?? "未记录"}</dd></div>;
}
function TaskDetail({task}:{task:Task|undefined}) {
  return <aside id="task-detail" aria-labelledby="detail-title">
    <h3 id="detail-title">任务详情</h3>{task ? <>
      <p className="mono">{task.task_id}</p><h4>{task.title}</h4><Status value={task.status}/>
      <dl><Field label="负责人">{task.owner_agent_uuid ?? "未分配"}</Field>
      <Field label="评审人">{task.reviewer_agent_uuid ?? "未分配"}</Field>
      <Field label="上级任务">{task.parent_task_uuid ?? "无"}</Field>
      <Field label="记录版本">{task.row_version}</Field>
      <Field label="最近事件序号">{task.last_event_sequence}</Field>
      {task.archived_at && <Field label="归档时间"><Time value={task.archived_at}/></Field>}</dl>
    </> : <p className="muted">暂无可查看的任务。</p>}</aside>;
}
export function latestOpen(sessions:Session[]) {
  return sessions.reduce<Session|undefined>((current,s) =>
    s.session_status !== "done" && (!current || BigInt(s.session_number) > BigInt(current.session_number)) ? s : current,undefined);
}
function App() {
  const [view,setView] = useState<View>({status:"尚未配对"});
  const [selected,select] = useState<string>();
  const viewer = useRef<Viewer | null>(null);
  useEffect(() => {
    const close = () => { viewer.current?.dispose(); viewer.current = null; select(undefined); setView({status:"尚未配对"}); };
    const restored = (e:PageTransitionEvent) => { if (e.persisted) close(); };
    window.addEventListener("pagehide",close); window.addEventListener("pageshow",restored);
    return () => { window.removeEventListener("pagehide",close); window.removeEventListener("pageshow",restored); viewer.current?.dispose(); };
  },[]);
  const pair = () => {
    viewer.current?.dispose(); select(undefined);
    viewer.current = new Viewer(setView); void viewer.current.pair();
  };
  const state = view.record?.snapshot, data = state?.data;
  const current = data && latestOpen(data.sessions);
  const task = data?.tasks.find(t => t.task_uuid === selected) ?? data?.tasks[0];
  return <><a className="skip" href="#main">跳至主要内容</a>
    <aside className="rail"><div className="brand"><i aria-hidden="true"/>Visual Story Studio</div>
      <nav aria-label="项目导航"><a href="#main">工作台</a>{data && <><a href="#tasks">项目任务</a>
      <a href="#sessions">会话历史</a><a href="#evidence">执行证据</a></>}</nav></aside>
    <main id="main" tabIndex={-1}><header className="top"><span>开发工作台</span>
      <span role="status" className="connection" data-testid="connection" data-live={view.status === "实时连接"}>{view.status}</span></header>
    {view.retry && <button className="primary" onClick={() => void viewer.current?.follow()}>重新连接</button>}
    {!data || !state ? <section className="pair"><div className="key-icon" aria-hidden="true">⌘</div>
      <h1>连接本机工作台</h1><p>通过启动服务的本机终端授权，查看当前项目的开发记录。</p>
      {view.code && <div className="pair-command"><span>在受信终端输入</span><pre>pair <b data-testid="pair-code">{view.code}</b></pre></div>}
      {!view.pairing && !view.retry && <button className="primary" onClick={pair}>开始配对</button>}</section> :
    <><div className="project"><div><p className="kicker">项目总览</p><h1>{data.project.name}</h1>
      <p className="project-id">{data.project.project_id}</p></div>
      <dl><Field label="环境">{environments[state.environment.toLowerCase()] ?? state.environment} · {state.environment}</Field>
      <Field label="观测时间"><Time value={state.observed_at}/></Field></dl></div>
      <section className="round" data-testid="current-round"><div><p className="kicker">当前轮次</p>
      <h2>{current ? "第 " + current.session_number + " 轮" : "当前没有进行中的轮次"}</h2></div>
      {current && <div><Status value={current.session_status}/><p>开始于 <Time value={current.started_at}/></p></div>}</section>
      <section id="tasks"><div className="section-head"><h2>项目任务</h2><span>{data.tasks.length} 项</span></div>
      <div className="task-grid"><div className="task-list">{data.tasks.length ? data.tasks.map(t =>
        <button key={t.task_uuid} aria-pressed={task?.task_uuid === t.task_uuid} aria-controls="task-detail" onClick={() => select(t.task_uuid)}>
          <span><small>{t.task_id}</small><strong>{t.title}</strong></span><Status value={t.status}/>
        </button>) : <p className="empty">项目尚无任务记录。</p>}</div><TaskDetail task={task}/></div></section>
      <section id="sessions"><div className="section-head"><h2>会话历史</h2><span>{data.sessions.length} 次</span></div>
      {data.sessions.length ? <ol className="records">{[...data.sessions].reverse().map(s => <li key={s.session_id}>
        <div><strong>第 {s.session_number} 轮</strong><small>{s.session_id}</small></div>
        <Time value={s.started_at}/><Status value={s.session_status}/></li>)}</ol> : <p className="empty">项目尚无会话记录。</p>}</section>
      <section id="evidence"><div className="section-head"><h2>执行证据</h2><span>{data.evidence.length} 条</span></div>
      {data.evidence.length ? <ul className="evidence">{data.evidence.map(e => <li key={e.evidence_id}>
        <h3>{e.kind}</h3><small>{e.evidence_id}</small><dl><Field label="信任级别">{e.trust_level}</Field>
        <Field label="采集时间"><Time value={e.captured_at}/></Field><Field label="退出码">{e.exit_code ?? "未记录"}</Field></dl>
      </li>)}</ul> : <p className="empty">项目尚无证据记录。</p>}</section></>}
    </main></>;
}
createRoot(document.getElementById("root")!).render(<App/>);
