import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Snapshot } from "./protocol";
import { reportData, revisionNumber, sealedReport, sessionDetail, UnsupportedReport } from "./reports";
import { AgentSessionRegistrations, ReportContent } from "./round-report";

const reference = {report_id:"sealed-1",revision:1,cutoff_sequence:"9007199254740993",content_hash:"a".repeat(64)};
const sourceId = "evidence:receipt-1";
const report = {
  ...reference,session_id:"session-1",
  sources:[{id:sourceId,kind:"evidence",label:"receipt"}],gaps:["无远端观测"],
  sections:[..."ABCDEFG"].map(code => ({
    code,title:"第 " + code + " 节",entries:[{kind:"declaration",text:"<script>foo()</script>",
      source_ids:[sourceId],cutoff_sequence:reference.cutoff_sequence}],
  })),
};
const session = {session_id:"session-1",started_at:"2026-11-18T00:00:00Z",session_number:"2",session_status:"done",latest_revision:2};
describe("round agent session registrations",() => {
  const detail = {session:{...session,latest_revision:0},task_uuids:[],revisions:[]};
  const first = {agent_session_id:"20000000-0000-4000-8000-000000000001",agent_id:"B01"};
  const second = {...first,agent_session_id:"20000000-0000-4000-8000-000000000002"};

  it("renders each registered execution for a role and binds the list to the requested round",() => {
    const response = {...detail,agent_sessions:[first,second]};
    const selected = sessionDetail(response,session.session_id);
    expect(selected.agent_sessions).toEqual([first,second]);
    const html = renderToStaticMarkup(<AgentSessionRegistrations sessions={selected.agent_sessions}/>);
    for (const row of [first,second])
      expect(html).toContain(`<li>岗位 <code>${row.agent_id}</code> · 执行会话 ID <code>${row.agent_session_id}</code></li>`);
    expect(() => sessionDetail(response,"other-round")).toThrow(UnsupportedReport);
  });

  it("distinguishes an empty registration list from a legacy response without the field",() => {
    const empty = sessionDetail({...detail,agent_sessions:[]},session.session_id);
    const legacy = sessionDetail(detail,session.session_id);
    expect(empty.agent_sessions).toEqual([]);
    expect(legacy.agent_sessions).toBeUndefined();
    expect(renderToStaticMarkup(<AgentSessionRegistrations sessions={empty.agent_sessions}/>)).toContain("本轮尚无执行会话登记记录");
    expect(renderToStaticMarkup(<AgentSessionRegistrations sessions={legacy.agent_sessions}/>)).toContain("服务未提供本轮的执行会话登记信息");
  });

  it("rejects malformed references and duplicate execution IDs even across roles",() => {
    for (const agent_sessions of [null,{},[null],[{agent_id:"B01"}],[{...first,agent_session_id:"unknown"}],
      [{...first,agent_id:""}],[{...first,agent_id:".."}],[{...first,agent_id:"B01\n"}],[{...first,agent_id:"B/01"}],
      [first,first],[first,{...first,agent_id:"D01"}]])
      expect(() => sessionDetail({...detail,agent_sessions},session.session_id)).toThrow(UnsupportedReport);
  });
});

describe("immutable report history",() => {
  it("binds the response to the authenticated overview",() => {
    const scope = {instance_id:"instance",environment:"development",project_id:"project",data_generation:"g1"} as Snapshot;
    const envelope = {...scope,schema_version:1,data:{report}};
    expect(reportData(envelope,scope).report).toBe(report);
    for (const key of ["instance_id","environment","project_id","data_generation","schema_version"])
      expect(() => reportData({...envelope,[key]:"other"},scope)).toThrow(UnsupportedReport);
  });

  it("orders the selectable revisions and checks the session and latest revision",() => {
    const detail = {session,task_uuids:["task"],revisions:[reference,{...reference,report_id:"sealed-2",revision:2}]};
    expect(sessionDetail(detail,session.session_id).revisions.map(r => r.revision)).toEqual([2,1]);
    expect(() => sessionDetail(detail,"other")).toThrow(UnsupportedReport);
    expect(() => sessionDetail({...detail,revisions:[reference]},session.session_id)).toThrow(UnsupportedReport);
    expect(() => sessionDetail({...detail,revisions:[detail.revisions[1],detail.revisions[1]]},session.session_id)).toThrow(UnsupportedReport);
    expect(sessionDetail({...detail,session:{...session,latest_revision:0},revisions:[]},session.session_id).revisions).toEqual([]);
  });

  it("rejects other revisions and mismatched public references or cutoff",() => {
    for (const change of [{session_id:"other"},{revision:2},{report_id:"other"},{content_hash:"b".repeat(64)},
      {cutoff_sequence:"4"},{sources:[]},{sections:report.sections.slice(1)}])
      expect(() => sealedReport({...report,...change},session.session_id,reference)).toThrow(UnsupportedReport);
    for (const change of [{cutoff_sequence:"9007199254740994"},{kind:"unknown"}]) {
      const sections = structuredClone(report.sections);
      Object.assign(sections[0].entries[0],change);
      expect(() => sealedReport({...report,sections},session.session_id,reference)).toThrow(UnsupportedReport);
    }
  });

  it("reads pre-window revisions by number and pins their authenticated immutable references",() => {
    const revisions = Array.from({length:100},(_,i) => ({...reference,revision:150-i}));
    const detail = sessionDetail({session:{...session,latest_revision:150},task_uuids:[],revisions},session.session_id);
    expect(detail.revisions.at(-1)?.revision).toBe(51);
    for (const input of ["1","50","51","150"]) expect(revisionNumber(input,150)).toBe(Number(input));
    for (const input of ["","0","01","1e2","-1"," 3","1.2","151","42949672960"])
      expect(revisionNumber(input,150)).toBeUndefined();
    const old = {...report,report_id:"legacy:sealed.round_1"};
    const identity = {revision:1,report_id:old.report_id};
    const first = sealedReport(old,session.session_id,identity);
    expect(sealedReport(old,session.session_id,{revision:1})).toEqual(first);
    expect(() => sealedReport({...old,report_id:"different-safe-id"},session.session_id,identity)).toThrow(UnsupportedReport);
    expect(sealedReport(old,session.session_id,first)).toEqual(first);
    for (const mismatch of [{report_id:"bc0c35c6-993c-4441-b27d-a93b08aa1946"},
      {cutoff_sequence:"9007199254740994"},{content_hash:"b".repeat(64)}])
      expect(() => sealedReport({...old,...mismatch},session.session_id,first)).toThrow(UnsupportedReport);
    for (const mismatch of [{report_id:""}, {report_id:"unrecognized/path"}, {report_id:"x".repeat(257)}, {session_id:"other"}, {revision:2}])
      expect(() => sealedReport({...old,...mismatch},session.session_id,{revision:1})).toThrow(UnsupportedReport);
  });

  it("renders all seven sections, attribution, gaps and local evidence anchors as escaped text",() => {
    const html = renderToStaticMarkup(<ReportContent report={sealedReport(report,session.session_id,reference)}/>);
    for (const code of "ABCDEFG") expect(html).toContain(`data-section="${code}"`);
    for (const value of ["声明","无远端观测",reference.content_hash,reference.cutoff_sequence,
      'href="#report-source-0"','id="report-source-0"',sourceId,"&lt;script&gt;"]) expect(html).toContain(value);
    expect(html).not.toContain("<script>");
  });
});
