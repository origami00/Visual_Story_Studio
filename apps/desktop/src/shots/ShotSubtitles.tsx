import {useEffect,useMemo,useRef,useState} from 'react'
import {invoke} from '@tauri-apps/api/core'
import {Dialog} from '../UI'

type Format='srt'|'vtt'
type Change='lineEndings'|'tabsToSpaces'|'blankLinesRemoved'|'webVttEntities'
type Issue={kind:'unknownDuration'|'unknownStart'|'formatRange'|'overrideMarkup'|'subRipMarkup'}
  |{kind:'controlCharacter';code:string}
type Row={
  shotId:string;title:string;start:string|null;end:string|null;cue:number|null;text:string|null;changes:Change[];issues:Issue[]
}
type Preview={
  title:string;revision:number;format:Format;rows:Row[];cueCount:number;totalTimecode:string|null;
  blocker:'emptyTable'|'shotIssues'|'noDialogue'|null;fileName:string|null;seal:string|null
}

const pageSize=24
const changes:Record<Change,string>={
  lineEndings:'换行转换为 LF',
  tabsToSpaces:'制表符替换为四个空格',
  blankLinesRemoved:'移除空白行',
  webVttEntities:'将 &、<、> 编码为 WebVTT 字符实体',
}
const blockers={
  emptyTable:'镜头表为空。添加镜头后可预览字幕。',
  shotIssues:'请修正下列镜头的问题后再导出整份字幕。',
  noDialogue:'已保存的镜头表没有对白。',
}

function issueMessage(issue:Issue,format:Format){
  switch(issue.kind){
    case 'unknownDuration':return '镜头时长未定。'
    case 'unknownStart':return '前序镜头时长未定，无法确定本镜头起点。'
    case 'formatRange':return format==='srt'?'超出 SRT 可交付时码 99:59:59,999。':'超出 WebVTT 可精确交付的毫秒范围。'
    case 'overrideMarkup':return '对白包含可能控制字幕样式、空格或换行的 ASS 标记。'
    case 'subRipMarkup':return 'SRT 无法稳定保留对白中的尖括号或字符实体。可选用 WebVTT。'
    case 'controlCharacter':return '对白包含无法交付的控制字符 '+issue.code+'。'
  }
}

function errorMessage(code:string){
  switch(code){
    case 'REVISION_CONFLICT':return '预览对应的镜头表已更新。请读取最新镜头表并重新预览。'
    case 'SHOT_SUBTITLES_EXISTS':return '此文件夹已存在同名字幕。可以选择另一个文件夹。'
    case 'SHOT_SUBTITLES_LIMIT':return '此镜头表超出单份字幕容量（4096 个镜头或 4 MiB）。'
    case 'SHOT_SUBTITLES_BLOCKED':return '字幕仍有待处理的问题。请重新预览。'
    case 'SHOT_SUBTITLES_IO':return '无法写入字幕。请核对所选位置并重试。'
    default:return '无法预览或导出已保存的镜头对白字幕。'
  }
}

function errorCode(cause:unknown){
  return cause instanceof Error?cause.message:String(cause)
}

export function ShotSubtitles({projectId,workId,shotRevision,onClose,onReload,onPublishing}:{
  projectId:string;workId:string;shotRevision:number;onClose:()=>void;onReload:()=>void;onPublishing:(active:boolean)=>void
}){
  const [format,setFormat]=useState<Format>('srt')
  const [attempt,setAttempt]=useState(0)
  const [page,setPage]=useState(0)
  const [preview,setPreview]=useState<Preview>()
  const [loading,setLoading]=useState(true)
  const [writing,setWriting]=useState(false)
  const [error,setError]=useState('')
  const [receipt,setReceipt]=useState('')
  const pending=useRef(false)
  const request=useMemo(()=>({projectId,workId,shotRevision,format}),[projectId,workId,shotRevision,format])
  useEffect(()=>{
    let live=true
    setPreview(undefined);setLoading(true);setError('');setReceipt('');setPage(0)
    invoke<Preview>('preview_shot_subtitles',{request}).then(data=>{
      if(data.revision!==request.shotRevision || data.format!==request.format)throw Error('REVISION_CONFLICT')
      if(live)setPreview(data)
    }).catch(cause=>{if(live)setError(errorCode(cause))}).finally(()=>{if(live)setLoading(false)})
    return ()=>{live=false}
  },[request,attempt])

  async function publish(){
    if(!preview?.seal || !preview.fileName || preview.blocker || loading || pending.current || receipt || preview.format!==format)return
    pending.current=true;setWriting(true);onPublishing(true);setError('')
    try{
      const name=await invoke<string|null>('publish_shot_subtitles',{request,seal:preview.seal})
      if(name!==null){
        if(name!==preview.fileName)throw Error('SHOT_SUBTITLES_IO')
        setReceipt(name)
      }
    }catch(cause){
      const code=errorCode(cause)
      setError(code)
      if(code==='REVISION_CONFLICT' || code==='SHOT_SUBTITLES_BLOCKED')setPreview(undefined)
    }finally{pending.current=false;setWriting(false);onPublishing(false)}
  }

  const pageCount=Math.ceil((preview?.rows.length??0)/pageSize)
  const label=format==='srt'?'SRT':'WebVTT'
  return <Dialog title="镜头对白字幕" busy={writing} error={error&&errorMessage(error)} close={()=>{if(!pending.current)onClose()}}>
    <label>字幕格式<select aria-label="字幕格式" value={format} disabled={writing}
      onChange={event=>{setPreview(undefined);setFormat(event.currentTarget.value==='srt'?'srt':'vtt')}}>
      <option value="srt">SRT</option><option value="vtt">WebVTT</option>
    </select></label>
    <p>字幕使用已保存的镜头对白，时码覆盖整个镜头。无对白的镜头仍占用时间。输出为 UTF-8，可在剪辑时按语音校对。</p>
    <details>
      <summary>文本转换与格式限制</summary>
      <ul>
        <li>CRLF 和 CR 换行转换为 LF，制表符替换为四个空格，移除空白行。</li>
        <li>除 CR、LF 和制表符外，控制字符以及 U+2028–U+202E、U+2066–U+2069、U+FEFF 会阻止导出。</li>
        <li>对白含有 <code>{String.raw`{\、\N、\n、\h`}</code> 时需先修正，播放器可能将它们识别为 ASS 标记。</li>
        {format==='srt'
          ?<li>SRT 文件采用两位小时。遇到尖括号，或 & 后面直接接 ASCII 字母、数字、# 时，需改用 WebVTT 或修正对白。</li>
          :<li>WebVTT 将 <code>{'&、<、>'}</code> 编码为字符实体，在播放器中显示原字符。</li>}
      </ul>
    </details>
    {loading&&<p role="status">正在核对已保存的镜头时码和对白…</p>}
    {preview&&<>
      <h3>{preview.title}</h3>
      <p>{preview.rows.length} 个镜头 · {preview.cueCount} 条可生成的字幕 · 完整时长 {preview.totalTimecode??'待定'}</p>
      {preview.blocker&&<p role="status">{blockers[preview.blocker]}</p>}
      {preview.fileName&&<p>文件名 <span className="sh-subtitle-file">{preview.fileName}</span></p>}
      {preview.rows.length>0&&<ol key={page} className="sh-exchange-rows sh-subtitle-rows" aria-label="对白字幕预览" start={page*pageSize+1}>
        {preview.rows.slice(page*pageSize,(page+1)*pageSize).map(row=><li key={row.shotId}>
          <strong>{row.title}</strong>
          <p className="sh-subtitle-clock">{row.start??'待定'} → {row.end??'待定'}</p>
          {row.cue!==null?<small>字幕 {row.cue}</small>:!row.issues.length&&<small>无对白</small>}
          {row.text!==null&&<pre aria-label="字幕文件中的对白">{row.text}</pre>}
          {!!row.changes.length&&<small>写入时{row.changes.map(change=>changes[change]).join('、')}。</small>}
          {row.issues.map(issue=><p key={issue.kind}>{issueMessage(issue,format)}</p>)}
        </li>)}
      </ol>}
      {pageCount>1&&<nav className="sh-subtitle-pages" aria-label="字幕预览分页">
        <button type="button" disabled={writing||page===0} onClick={()=>setPage(value=>value-1)}>上一页</button>
        <span aria-live="polite">第 {page+1} 页，共 {pageCount} 页</span>
        <button type="button" disabled={writing||page+1>=pageCount} onClick={()=>setPage(value=>value+1)}>下一页</button>
      </nav>}
    </>}
    {receipt&&<p role="status">已导出镜头对白字幕 · {receipt}</p>}
    <div className="actions">
      <button type="button" disabled={writing} onClick={onClose}>返回镜头表</button>
      {error==='REVISION_CONFLICT'
        ?<button type="button" disabled={writing} onClick={onReload}>读取最新镜头表</button>
        :<button type="button" disabled={loading||writing} onClick={()=>setAttempt(value=>value+1)}>重新预览</button>}
      <button type="button" className="primary" disabled={loading||writing||!!receipt||!preview?.seal||!!preview.blocker}
        onClick={()=>void publish()}>选择文件夹并导出 {label}</button>
    </div>
  </Dialog>
}
