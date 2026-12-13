export type FidelityStatus='matched'|'differences'|'unavailable'
export type FidelityField='kind'|'text'|'sceneNumber'|'speaker'|'delivery'|'paragraph'
export type FidelitySample={kind:string;text:string;leadingOmitted:boolean;trailingOmitted:boolean;sceneNumber:string|null;speaker:string|null;delivery:string|null}
export type FidelityChange={paragraph:number;fields:FidelityField[];before:FidelitySample|null;after:FidelitySample|null}
export type FidelityReport={status:FidelityStatus;outputSha256:string;sourceParagraphs:number;returnedParagraphs:number|null;changedParagraphs:number;examples:FidelityChange[];truncated:boolean}
const fields=new Set(['kind','text','sceneNumber','speaker','delivery','paragraph'])
const integer=(n:unknown,min=0,max=40000)=>Number.isSafeInteger(n)&&Number(n)>=min&&Number(n)<=max
const hash=(s:unknown)=>typeof s==='string'&&/^[a-f0-9]{64}$/.test(s)
function sample(value:unknown):value is FidelitySample{
 if(!value||typeof value!=='object')return false;const s=value as FidelitySample
 return typeof s.kind==='string'&&s.kind.length>0&&s.kind.length<=64&&typeof s.text==='string'&&s.text.length<=480&&typeof s.leadingOmitted==='boolean'&&typeof s.trailingOmitted==='boolean'&&[s.sceneNumber,s.speaker,s.delivery].every(v=>v===null||typeof v==='string'&&v.length<=480)
}
/** A receipt for another byte stream must never authorize the displayed export. */
export function checkFidelity(value:unknown,digest:unknown):FidelityReport{
 if(!value||typeof value!=='object')throw Error('INTERCHANGE_CHANGED');const r=value as FidelityReport
 if(!hash(digest)||!hash(r.outputSha256)||r.outputSha256!==digest||!integer(r.sourceParagraphs,1)||!integer(r.changedParagraphs)||typeof r.truncated!=='boolean'||!Array.isArray(r.examples)||r.examples.length>12||r.examples.length>r.changedParagraphs||r.truncated!==(r.changedParagraphs>r.examples.length))throw Error('INTERCHANGE_CHANGED')
 if(r.status==='unavailable'){if(r.returnedParagraphs!==null||r.changedParagraphs!==0||r.examples.length)throw Error('INTERCHANGE_CHANGED');return r}
 if(!['matched','differences'].includes(r.status)||!integer(r.returnedParagraphs)||r.changedParagraphs>Math.max(r.sourceParagraphs,r.returnedParagraphs!)||(r.status==='matched'&&(r.changedParagraphs!==0||r.returnedParagraphs!==r.sourceParagraphs))||(r.status==='differences'&&(r.changedParagraphs===0||r.examples.length===0)))throw Error('INTERCHANGE_CHANGED')
 let previous=0
 for(const e of r.examples){if(!e||!integer(e.paragraph,1,Math.max(r.sourceParagraphs,r.returnedParagraphs!))||e.paragraph<=previous||!Array.isArray(e.fields)||!e.fields.length||e.fields.some(f=>!fields.has(f))||new Set(e.fields).size!==e.fields.length||(e.paragraph<=r.sourceParagraphs?!sample(e.before):e.before!==null)||(e.paragraph<=r.returnedParagraphs!?!sample(e.after):e.after!==null))throw Error('INTERCHANGE_CHANGED');previous=e.paragraph}
 return r
}
export function visibleWhitespace(text:string){return text.replace(/\r/g,'␍').replace(/\n/g,'↵\n').replace(/\t/g,'⇥')}
