import {useRef,useState,type ReactNode} from 'react'
import type {LinkedSession,Source} from './session'
import {SessionManuscript} from './useLinkedViews'
import {proseVariables} from '../ProseStylePanel'
import type {ProsePreferences} from '../proseStyle'
import './linked-views.css'
export function LinkedPane({pane,linked,session,source,title,workTitle,fontSize,style,children,findBar,onLineJump}:{pane:string;linked:boolean;session:LinkedSession;source:Source;title:string;workTitle:string;fontSize:number;style:ProsePreferences;children:ReactNode;findBar?:ReactNode;onLineJump:(area:HTMLTextAreaElement|null)=>void}){
 const field=useRef<HTMLTextAreaElement>(null),[cursor,position]=useState({line:1,column:1,selected:0})
 return <div className="linked-reference pane-fill">
  <div className="linked-reader pane-fill" hidden={linked}>{children}</div>
  {linked&&<div className="paper pane-fill prose-styled linked-paper" style={proseVariables(style)}>
   {findBar}<div className="linked-heading"><strong>{workTitle} · {title}</strong><small>同一正文会话 · 修订 {source.revision} · {session.activePane===pane?'正在此处编辑':'点击正文以编辑'}</small></div>
   <SessionManuscript pane={pane} source={source} session={session} field={field} fontSize={fontSize} label="联动正文" onCursor={position} layoutKey={JSON.stringify(style)}/>
   <div className="writing-foot"><span>同一保存与撤销记录</span><span className="spacer"/>
    <button className="jump-position" title="转到行列　Ctrl+G" onClick={()=>onLineJump(field.current)}>行 {cursor.line}　列 {cursor.column}</button>
    {cursor.selected>0&&<span>已选 {cursor.selected}</span>}</div>
  </div>}
 </div>
}
