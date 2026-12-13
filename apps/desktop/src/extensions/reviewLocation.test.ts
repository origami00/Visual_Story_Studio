import {describe,expect,it} from 'vitest'
import type {ChapterContext,Finding,InstalledExtension,Preview} from './api'
import {checkedLocation,sameLocation} from './reviewLocation'
const context:ChapterContext={projectId:'project',documentId:'actual-second-document',chapterId:'actual-second-chapter',documentRevision:8}
const entry:InstalledExtension={enabled:true,compatible:true,manifestSha256:'a'.repeat(64),manifest:{contractVersion:2,extensionId:'org.example.review',version:'1.0.0',hostRequirement:'^0.1',name:'词语审阅',publisher:'作者',description:'',capabilities:['readSavedChapter'],action:{kind:'review',rules:[]}}}
const finding:Finding={id:'b'.repeat(64),ruleId:'term',label:'作者术语',severity:'advice',line:2,column:4,characters:2,excerpt:'𠮷文字',start:5,end:8,text:'𠮷词'}
const preview=():Preview=>({...context,extensionId:entry.manifest.extensionId,manifestSha256:entry.manifestSha256,textSha256:'c'.repeat(64),chapterTitle:'副稿章节',output:{kind:'review',findings:[structuredClone(finding)],truncated:false}})
describe('native review evidence to exact normalized UTF-16 navigation',()=>{
 it('keeps actual second-document IDs and astral-character units',()=>{const p=preview(),target=checkedLocation(p,p,finding,context,entry);expect(target.documentId).toBe('actual-second-document');expect(target.end-target.start).toBe('𠮷词'.length);expect(target.text).toBe('𠮷词');expect(sameLocation(target,{...target})).toBe(true);expect(sameLocation(target,{...target,documentId:'same-work-primary-document'})).toBe(false)})
 it.each(['project','document','chapter','revision','manifest','body','finding','duplicate','range','text','formatted'])('refuses %s drift rather than falling back to a guessed position',kind=>{
  const original=preview(),next=structuredClone(original)
  if(kind==='project')next.projectId='other'
  if(kind==='document')next.documentId='primary'
  if(kind==='chapter')next.chapterId='other-chapter'
  if(kind==='revision')next.documentRevision++
  if(kind==='manifest')next.manifestSha256='d'.repeat(64)
  if(kind==='body')next.textSha256='d'.repeat(64)
  if(next.output.kind==='review'){
   if(kind==='finding')next.output.findings=[]
   if(kind==='duplicate')next.output.findings.push(structuredClone(finding))
   if(kind==='range')next.output.findings[0].start++
   if(kind==='text')next.output.findings[0].text='别词'
  }
  if(kind==='formatted')next.output={kind:'formatted',text:'not review evidence'}
  expect(()=>checkedLocation(next,original,finding,context,entry)).toThrow('EXTENSION_DOCUMENT_CHANGED')
 })
})
