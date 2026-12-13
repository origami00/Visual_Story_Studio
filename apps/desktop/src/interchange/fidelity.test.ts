import {describe,expect,it} from 'vitest'
import {checkFidelity,visibleWhitespace,type FidelityReport} from './fidelity'
const digest='a'.repeat(64)
const matched=():FidelityReport=>({status:'matched',outputSha256:digest,sourceParagraphs:1,returnedParagraphs:1,changedParagraphs:0,examples:[],truncated:false})
const differing=():FidelityReport=>({...matched(),status:'differences',changedParagraphs:1,examples:[{paragraph:1,fields:['text'],before:{kind:'action',text:'𠮷\r\n尾\t',leadingOmitted:false,trailingOmitted:false,sceneNumber:null,speaker:null,delivery:null},after:{kind:'action',text:'𠮷\n尾\t',leadingOmitted:false,trailingOmitted:false,sceneNumber:null,speaker:null,delivery:null}}]})
describe('complete-byte fidelity receipts',()=>{
 it('accepts checked text separately from an explicitly unavailable check',()=>{expect(checkFidelity(matched(),digest).status).toBe('matched');expect(checkFidelity({...matched(),status:'unavailable',returnedParagraphs:null},digest).status).toBe('unavailable')})
 it('accepts concrete changes while retaining the original invisible characters',()=>{const r=checkFidelity(differing(),digest);expect(r.examples[0].before?.text).toBe('𠮷\r\n尾\t');expect(visibleWhitespace(r.examples[0].before!.text)).toBe('𠮷␍↵\n尾⇥')})
 it('rejects an audit for another byte stream',()=>{expect(()=>checkFidelity(matched(),'b'.repeat(64))).toThrow('INTERCHANGE_CHANGED')})
 it.each(['count','false-match','missing-row','missing-sample','unknown-field','duplicate-fields','unordered-examples','unavailable-with-result','oversized-excerpt','false-truncation'])('rejects %s instead of presenting a trusted export',kind=>{
  const r=differing()
  if(kind==='count')r.changedParagraphs=2
  if(kind==='false-match')r.status='matched'
  if(kind==='missing-row')r.examples[0].paragraph=2
  if(kind==='missing-sample')r.examples[0].before=null
  if(kind==='unknown-field')r.examples[0].fields=['identity' as 'text']
  if(kind==='duplicate-fields')r.examples[0].fields=['text','text']
  if(kind==='unordered-examples'){r.sourceParagraphs=2;r.returnedParagraphs=2;r.changedParagraphs=2;r.examples.push({...r.examples[0]})}
  if(kind==='unavailable-with-result')r.status='unavailable'
  if(kind==='oversized-excerpt')r.examples[0].before!.text='𠮷'.repeat(241)
  if(kind==='false-truncation')r.truncated=true
  expect(()=>checkFidelity(r,digest)).toThrow('INTERCHANGE_CHANGED')
 })
})
