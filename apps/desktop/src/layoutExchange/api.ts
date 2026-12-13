import {invoke} from '@tauri-apps/api/core'
import {validLayout,type Node} from '../layout'
export interface PublicTemplate{name:string;layout:Node}
export interface Preview{token:string;sha256:string;bytes:number;template:PublicTemplate}
export interface Confirm{token:string;expectedSha256:string;confirmed:boolean}
export const exchangeApi={
 preview:(template:PublicTemplate)=>invoke<Preview>('preview_layout_exchange',{template}),
 inspect:()=>invoke<Preview|null>('inspect_layout_exchange'),
 confirm:(request:Confirm,name:string)=>invoke<PublicTemplate>('confirm_layout_exchange',{request,name}),
 publish:(request:Confirm)=>invoke<string|null>('publish_layout_exchange',{request}),
 release:(token:string)=>invoke<void>('release_layout_exchange',{token}),
}
export function publicName(name:string){return typeof name==='string'&&name===name.trim()&&name.length>0&&name.length<=40&&!/^[\s\u200b-\u200f\ufeff]*$/u.test(name)&&!/[\u0000-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069<>:"/\\|]/u.test(name)}
export function checkedTemplate(t:PublicTemplate){
 if(!t||Object.keys(t).sort().join()!=='layout,name'||!publicName(t.name)||!validLayout(t.layout))throw Error('LAYOUT_EXCHANGE_INVALID')
 let serial=0
 function neutral(n:Node):boolean{const i=++serial;return 'kind'in n?n.id===(n.kind==='script'?'script':'pane-'+i):n.id==='split-'+i&&neutral(n.first)&&neutral(n.second)}
 if(!neutral(t.layout))throw Error('LAYOUT_EXCHANGE_INVALID')
 return t
}
export function checkedPreview(p:Preview){
 if(!p||Object.keys(p).sort().join()!=='bytes,sha256,template,token'||!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(p.token)||!/^[0-9a-f]{64}$/.test(p.sha256)||!Number.isSafeInteger(p.bytes)||p.bytes<1||p.bytes>32768)throw Error('LAYOUT_EXCHANGE_INVALID')
 checkedTemplate(p.template);return p
}
const errors:Record<string,string>={LAYOUT_EXCHANGE_INVALID:'布局文件的字段、区域或编号不符合安全格式。原文件和本机配置已保留。',LAYOUT_EXCHANGE_LIMIT:'布局文件超过 32 KiB 或区域数量、层级限制。',LAYOUT_EXCHANGE_UNSUPPORTED:'暂不支持此布局格式版本。请保留原文件。',LAYOUT_EXCHANGE_NAME:'请使用不含路径、控制字符或标记的简短单行名称。',LAYOUT_EXCHANGE_STALE:'此预览已失效，请重新核验布局。',LAYOUT_EXCHANGE_CONFIRMATION:'请先核对预览并明确确认。',LAYOUT_EXCHANGE_IO:'无法读取或另存布局副本，请检查权限后重试。'}
export function explain(error:unknown){const s=error instanceof Error?error.message:String(error);return errors[s]??s}
