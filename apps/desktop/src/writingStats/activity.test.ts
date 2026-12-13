import { expect, it } from 'vitest'
import { aggregate, localDay, type ActivityQuery, type VerifiedOperation } from './activity'

const window = localDay('2026-12-13')
const query: ActivityQuery = {projectId:'p',workId:'w',documentId:'d',expectedRevision:12,
  sessionStartRevision:6, ...window}
const save: VerifiedOperation = { commandId:'one', revision:6, completedAt:query.dayStart,
  commandType:'chapter.save', source:'user', batchId:null, inserted:10, removed:3 }
const report = {schema:1, query, dayComplete:true, sessionComplete:true, operations:[save]}

it('counts one verified receipt once and separates the local day from the opening revision', () => {
  const result = aggregate(query, {...report, operations:[
    save, {...save},
    {...save,commandId:'two',revision:7,completedAt:query.dayEnd,inserted:1,removed:9},
    {...save,commandId:'three',revision:8,batchId:'automatic-replace'},
    {...save,commandId:'four',revision:9,commandType:'history.restore'},
    {...save,commandId:'five',revision:10,commandType:'draft.recover'},
    {...save,commandId:'six',revision:11,commandType:'chapter.merge'},
    {...save,commandId:'seven',revision:12,source:'system'},
  ]})
  expect(result.day).toEqual({inserted:10,removed:3,net:7,saves:1})
  expect(result.session).toEqual({inserted:1,removed:9,net:-8,saves:1})
})

it('does not mistake missing evidence for a verified zero day', () => {
  expect(aggregate(query,{...report,dayComplete:false}).day).toBeNull()
  expect(aggregate(query,{...report,sessionComplete:false}).session).toBeNull()
  expect(aggregate(query,{...report,operations:[]}).day).toEqual({inserted:0,removed:0,net:0,saves:0})
  const firstView = {...query,sessionStartRevision:null}
  expect(aggregate(firstView,{...report,query:firstView}).session).toBeNull()
})

it('rejects a different project, stale revision, conflicting receipt, duplicate revision and missing provenance', () => {
  for (const patch of [{projectId:'q'},{workId:'y'},{documentId:'old'},{expectedRevision:13},
      {dayStart:query.dayStart-1},{sessionStartRevision:5}]) {
    expect(()=>aggregate(query,{...report,query:{...query,...patch}})).toThrow()
  }
  for (const patch of [{removed:4},{inserted:-1},{inserted:1.2},{commandId:'other'},
      {revision:13},{batchId:undefined},{completedAt:NaN}]) {
    expect(()=>aggregate(query,{...report,operations:[save,{...save,...patch} as VerifiedOperation]})).toThrow()
  }
  expect(()=>localDay('2026-02-29')).toThrow()
})


it('supports a verified legacy save, with one event contributing to both periods', () => {
  const event={...save,commandType:'document.save',revision:12,completedAt:query.dayEnd-1}
  const {day,session}=aggregate(query,{...report,operations:[event]})
  expect(day).toEqual({inserted:10,removed:3,net:7,saves:1})
  expect(session).toEqual(day)
})

it('refuses unsafe totals and out-of-order revision windows', () => {
  const first={...save,inserted:Number.MAX_SAFE_INTEGER}
  expect(()=>aggregate(query,{...report,operations:[first,{...save,revision:7,commandId:'two'}]})).toThrow()
  const bad={...query,sessionStartRevision:13}
  expect(()=>aggregate(bad,{...report,query:bad})).toThrow()
})
