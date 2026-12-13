// Run the exact GUI binary through inherited pipes. No project is opened and
// no interaction with the user's registration directory is requested.
import assert from 'node:assert/strict'
import {spawnSync} from 'node:child_process'
import {createHash,randomUUID} from 'node:crypto'
import {readFileSync} from 'node:fs'
import {basename,resolve} from 'node:path'

assert.equal(process.platform,'win32')
const exe=resolve(process.argv[2])
assert.equal(basename(exe),'vss-desktop-dev.exe')
const hash=()=>createHash('sha256').update(readFileSync(exe)).digest('hex')
assert.equal(hash(),process.argv[3])
const request={schemaVersion:1,environmentId:'development',command:{type:'status'}}
function exchange(input,code,expected,extra=[]){
  const child=spawnSync(exe,['--cli','--exercise='+randomUUID(),...extra],{
    input:typeof input==='string'?input:JSON.stringify(input),
    encoding:'utf8',windowsHide:true,timeout:30000,maxBuffer:128*1024,
  })
  if(child.error)throw child.error
  assert.equal(child.signal,null)
  assert.equal(child.status,code)
  assert.equal(child.stderr,'')
  assert.match(child.stdout,/^\{[^\r\n]*\}\r?\n$/u)
  assert.deepEqual(JSON.parse(child.stdout),expected)
}
exchange(request,0,{ok:true,result:{environment:'development',schemaVersion:1,
  authorization:'interactive-native-per-request'}})
const invalid={ok:false,code:'COMMAND_INVALID'}
exchange({...request,environmentId:'different'},2,{ok:false,code:'ENVIRONMENT_MISMATCH'})
exchange({...request,command:{type:'status',token:'untrusted'}},2,invalid)
exchange({...request,command:{type:'status',path:'任意目录'}},2,invalid)
for(const type of ['batchReview','batchRevert','batchRecoverRevert']){
  exchange({...request,command:{type,actorId:randomUUID(),skipConfirm:true}},2,invalid)
}
exchange(request,2,invalid,['--unknown'])
exchange(JSON.stringify(request)+' '.repeat(64*1024),2,invalid)
exchange(JSON.stringify(request)+'\n'+JSON.stringify(request),2,invalid)
const scope={projectId:randomUUID(),workId:randomUUID(),nodeId:randomUUID(),documentId:randomUUID()}
const inspect={...request,command:{type:'inspectStoryNode',...scope}}
const inspectNodes={...request,command:{type:'listStoryNodes',projectId:scope.projectId,workId:scope.workId}}
for(const field of ['sql','path','actorId','includeBody','includeLogs']) {
  exchange({...inspect,command:{...inspect.command,[field]:'untrusted'}},2,invalid)
}
exchange({...inspect,command:{...inspect.command,nodeId:'C:/outside-project'}},2,invalid)
for(const input of [inspect,inspectNodes]) exchange(input,4,{ok:false,code:'PROFILE_UNAVAILABLE'})
const draft={projectId:scope.projectId,workId:scope.workId,documentId:scope.documentId,
  chapterId:randomUUID(),commandId:randomUUID(),expectedRevision:1,action:{kind:'split',title:'右章节',offset:1}}
const chapterRequest={...request,command:{type:'previewChapterStructure',draft}}
exchange(chapterRequest,4,{ok:false,code:'PROFILE_UNAVAILABLE'})
exchange({...chapterRequest,command:{type:'previewChapterStructure',draft:{...draft,actorId:randomUUID()}}},2,invalid)
exchange({...chapterRequest,command:{type:'previewChapterStructure',draft:{...draft,action:{...draft.action,offset:0}}}},2,invalid)
assert.equal(hash(),process.argv[3])
console.log('Passed native CLI pipes, exact status, environment, request bounds and inspect profile denial')
