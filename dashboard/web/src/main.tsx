import { memo, useEffect, useRef, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { Viewer, type View } from "./client";
import { RoundReports } from "./round-report";
import { currentChecks, effectiveSyncStatus, type PullRequest, type Session, type Task } from "./protocol";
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
const ciLabels = {success:"通过",failure:"失败",pending:"等待中",unknown:"未知"};
const issueLabels = {offline:"离线",forbidden:"读取权限不足",rate_limited:"请求受限（403 / 429）",
  not_found:"远端资源不可用",incomplete:"采集不完整",head_changed:"提交已变化",protocol:"响应无效"};
function SyncTime({seconds}:{seconds:number|null}) {
  return seconds === null ? <>尚无记录</> : <Time value={new Date(seconds * 1000).toISOString()}/>;
}
function PullDetail({row,live}:{row:PullRequest;live:boolean}) {
  const [,refresh] = useState(0);
  useEffect(() => {
    const deadline = row.fresh_until;
    if (row.sync_status !== "fresh" || deadline == null) return;
    let timer:number;
    const schedule = () => {
      const delay = deadline * 1000 - Date.now();
      if (delay <= 0) refresh(n => n + 1);
      else timer = window.setTimeout(schedule, Math.min(delay, 2147483647));
    };
    schedule();
    return () => window.clearTimeout(timer);
  }, [row.sync_status,row.fresh_until]);
  const nowSeconds = Math.floor(Date.now() / 1000);
  const syncStatus = effectiveSyncStatus(row,nowSeconds);
  const current = currentChecks(row,live,nowSeconds);
  const pr = row.pr;
  return <section className="pull-detail">
    <h4><a href={`https://github.com/${row.repository}/pull/${row.pull_number}`} rel="noreferrer">{row.repository} #{row.pull_number}</a></h4>
    <dl><Field label="同步状态">{{never:"尚未采集",syncing:"同步中",fresh:"已同步",stale:"已过期"}[syncStatus]}{row.issue && " · " + issueLabels[row.issue]}</Field>
    <Field label="最近观测的 PR 状态">{pr ? {open:"开放",closed:"已关闭",merged:"已合并",draft:"草稿"}[pr.state] : "尚无记录"}</Field>
    <Field label="最近观测的提交"><code>{pr?.head_sha ?? "尚无记录"}</code></Field>
    <Field label="当前 CI 汇总">{current ? ciLabels[row.ci] : "未知"}</Field>
    <Field label="必需检查">{row.checks.length ? <ul>{row.checks.map((check,index) =>
      <li key={index}>{check.name}{check.app_id !== null && `（App ${check.app_id}）`} · {current ? ciLabels[check.state] : "未知"}</li>)}</ul> : "尚无检查记录"}</Field>
    <Field label="最近尝试"><SyncTime seconds={row.last_attempt_at}/></Field>
    <Field label="最近同步成功"><SyncTime seconds={row.last_success_at}/></Field>
    <Field label="下次计划同步"><SyncTime seconds={row.next_sync_at}/></Field></dl>
  </section>;
}
function TaskDetail({task,pulls,live}:{task:Task|undefined;pulls:PullRequest[];live:boolean}) {
  return <aside id="task-detail" aria-labelledby="detail-title">
    <h3 id="detail-title">任务详情</h3>{task ? <>
      <p className="mono">{task.task_id}</p><h4>{task.title}</h4><Status value={task.status}/>
      <dl><Field label="负责人">{task.owner_agent_uuid ?? "未分配"}</Field>
      <Field label="评审人">{task.reviewer_agent_uuid ?? "未分配"}</Field>
      <Field label="上级任务">{task.parent_task_uuid ?? "无"}</Field>
      <Field label="记录版本">{task.row_version}</Field>
      <Field label="最近事件序号">{task.last_event_sequence}</Field>
      {task.archived_at && <Field label="归档时间"><Time value={task.archived_at}/></Field>}</dl>
      <h4>当前轮次的拉取请求</h4>{pulls.length ? pulls.map(row =>
        <PullDetail key={row.repository + "/" + row.pull_number} row={row} live={live}/>) : <p>尚无关联 PR 记录。</p>}
    </> : <p className="muted">暂无可查看的任务。</p>}</aside>;
}
type SelectTask = (taskUuid:string) => void;

const TaskButton = memo(function TaskButton({
  task_uuid, task_id, title, status, selected, select,
}: Pick<Task, "task_uuid" | "task_id" | "title" | "status"> & {selected:boolean;select:SelectTask}) {
  return <button aria-pressed={selected} aria-controls="task-detail" onClick={() => select(task_uuid)}>
    <span><small>{task_id}</small><strong>{title}</strong></span><Status value={status}/>
  </button>;
});

const TaskList = memo(function TaskList({tasks,selected,select}: {
  tasks:Task[]; selected:string|undefined; select:SelectTask;
}) {
  return <div className="task-list">{tasks.length ? tasks.map(task =>
    <TaskButton key={task.task_uuid} task_uuid={task.task_uuid} task_id={task.task_id} title={task.title}
      status={task.status} selected={selected === task.task_uuid} select={select}/>) :
    <p className="empty">项目尚无任务记录。</p>}</div>;
});

export function latestOpen(sessions:Session[]) {
  return sessions.reduce<Session|undefined>((current,s) =>
    s.session_status !== "done" && (!current || BigInt(s.session_number) > BigInt(current.session_number)) ? s : current,undefined);
}
function App() {
  const [view,setView] = useState<View>({status:"尚未配对"});
  const [selected,select] = useState<string>();
  const [reportSession,selectReportSession] = useState("");
  const viewer = useRef<Viewer | null>(null);
  useEffect(() => {
    const close = () => { viewer.current?.dispose(); viewer.current = null; select(undefined); selectReportSession(""); setView({status:"尚未配对"}); };
    const restored = (e:PageTransitionEvent) => { if (e.persisted) close(); };
    window.addEventListener("pagehide",close); window.addEventListener("pageshow",restored);
    return () => { window.removeEventListener("pagehide",close); window.removeEventListener("pageshow",restored); viewer.current?.dispose(); };
  },[]);
  const pair = () => {
    viewer.current?.dispose(); select(undefined); selectReportSession("");
    viewer.current = new Viewer(setView); void viewer.current.pair();
  };
  const state = view.record?.snapshot, data = state?.data;
  const current = data && latestOpen(data.sessions);
  const task = data?.tasks.find(t => t.task_uuid === selected) ?? data?.tasks[0];
  return <><a className="skip" href="#main">跳至主要内容</a>
    <aside className="rail"><div className="brand"><i aria-hidden="true"/>Visual Story Studio</div>
      <nav aria-label="项目导航"><a href="#main">工作台</a>{data && <><a href="#tasks">项目任务</a>
      <a href="#sessions">会话历史</a><a href="#round-report">轮次报告</a><a href="#evidence">执行证据</a></>}</nav></aside>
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
      <div className="task-grid"><TaskList tasks={data.tasks} selected={task?.task_uuid} select={select}/>
        <TaskDetail task={task} live={view.status === "实时连接"}
          pulls={(data.github_pull_requests ?? []).filter(row => row.task_uuid === task?.task_uuid && row.development_session_id === current?.session_id)}/></div></section>
      <section id="sessions"><div className="section-head"><h2>会话历史</h2><span>{data.sessions.length} 次</span></div>
      {data.sessions.length ? <ol className="records">{[...data.sessions].reverse().map(s => <li key={s.session_id}>
        <div><strong>第 {s.session_number} 轮</strong><small>{s.session_id}</small></div>
        <Time value={s.started_at}/><Status value={s.session_status}/>
        <a href="#round-report" onClick={() => selectReportSession(s.session_id)} aria-label={`查看第 ${s.session_number} 轮报告`}>查看报告</a></li>)}</ol> : <p className="empty">项目尚无会话记录。</p>}</section>
      {viewer.current && <RoundReports viewer={viewer.current} live={view.status === "实时连接"}
        watermark={data.watermark} tasks={data.tasks} selectTask={select} sessions={data.sessions}
        current={current} selected={reportSession} select={selectReportSession}/>}
      <section id="evidence"><div className="section-head"><h2>执行证据</h2><span>{data.evidence.length} 条</span></div>
      {data.evidence.length ? <ul className="evidence">{data.evidence.map(e => <li key={e.evidence_id}>
        <h3>{e.kind}</h3><small>{e.evidence_id}</small><dl><Field label="信任级别">{e.trust_level}</Field>
        <Field label="采集时间"><Time value={e.captured_at}/></Field><Field label="退出码">{e.exit_code ?? "未记录"}</Field></dl>
      </li>)}</ul> : <p className="empty">项目尚无证据记录。</p>}</section></>}
    </main></>;
}
createRoot(document.getElementById("root")!).render(<App/>);
