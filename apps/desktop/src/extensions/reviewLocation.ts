import type {ChapterContext,Finding,InstalledExtension,Preview,ReviewLocation,Rule} from './api'
const hash=(s:unknown)=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s)
export function describeRule(rule:Rule){switch(rule.kind){case'literal':return `查找“${rule.needle}”`;case'maxLineLength':return `行长度上限 ${rule.characters}`;case'terminology':return `统一写法“${rule.preferred}”；核对 ${rule.variants.map(v=>'“'+v+'”').join('、')}（${rule.matchMode==='word'?'受限字词边界':'字面匹配'}）`;case'pairedPunctuation':return `核对 ${rule.pairs.map(p=>p.open+p.close).join(' ')}（${rule.acrossLines?'允许跨行配对':'逐行配对'}）`}}
export function checkedLocation(preview:Preview,original:Preview,finding:Finding,context:ChapterContext,entry:InstalledExtension):ReviewLocation{
 if(preview.projectId!==context.projectId||preview.documentId!==context.documentId||preview.chapterId!==context.chapterId||preview.documentRevision!==context.documentRevision||preview.extensionId!==entry.manifest.extensionId||preview.manifestSha256!==entry.manifestSha256||!hash(preview.textSha256)||preview.textSha256!==original.textSha256||preview.output.kind!=='review')throw Error('EXTENSION_DOCUMENT_CHANGED')
 const matches=preview.output.findings.filter(f=>f.id===finding.id)
 const f=matches[0]
 if(matches.length!==1||!f||!hash(f.id)||!Number.isSafeInteger(f.start)||!Number.isSafeInteger(f.end)||f.start<0||f.end<=f.start||f.end>2*1024*1024||typeof f.text!=='string'||f.text.length!==f.end-f.start||f.text.length>320||f.start!==finding.start||f.end!==finding.end||f.text!==finding.text)throw Error('EXTENSION_DOCUMENT_CHANGED')
 return {...context,extensionId:entry.manifest.extensionId,manifestSha256:entry.manifestSha256,textSha256:preview.textSha256,findingId:f.id,start:f.start,end:f.end,text:f.text}
}
export function sameLocation(a:ReviewLocation,b:ReviewLocation){return ['projectId','documentId','chapterId','documentRevision','extensionId','manifestSha256','textSha256','findingId','start','end','text'].every(k=>a[k as keyof ReviewLocation]===b[k as keyof ReviewLocation])}
