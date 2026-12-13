// Regression: a killed startup child (null exit code) used to hide the cause.
import assert from 'node:assert/strict'
import {finishStudioCleanup} from './studio-native.mjs'
for(const original of [new Error('Rust fixture startup timed out'),new assert.AssertionError({message:'Exact target must stay in this manuscript'})]){
 const calls=[]
 await assert.rejects(async()=>{
  let failed=false
  try {throw original} catch(error){failed=true;throw error} finally {
   await finishStudioCleanup([
    async()=>{calls.push('browser');throw new Error('browser closed during failure')},
    async()=>calls.push('server'),
    async()=>{calls.push('service');assert.equal(null,0,'Rust fixture integrity check')},
   ],failed)
  }
 },error=>error===original)
 assert.deepEqual(calls,['browser','server','service'])
}
const calls=[]
await finishStudioCleanup([async()=>calls.push('browser'),async()=>calls.push('server'),async()=>calls.push('service')],false)
assert.deepEqual(calls,['browser','server','service'])
const exitError=new assert.AssertionError({message:'Rust fixture integrity check',actual:1,expected:0})
await assert.rejects(()=>finishStudioCleanup([async()=>{},async()=>{},async()=>{throw exitError}],false),error=>error===exitError)
const earlierError=new Error('browser shutdown failed');let serviceChecked=false
await assert.rejects(()=>finishStudioCleanup([async()=>{throw earlierError},async()=>{},async()=>{serviceChecked=true;throw exitError}],false),error=>error===earlierError)
assert.equal(serviceChecked,true)
console.log('Passed startup/assertion error preservation, complete cleanup and strict successful-process exit checks')
