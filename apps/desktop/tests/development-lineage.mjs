// A pinned test oracle, never inferred from the project being inspected.
import { readFileSync } from 'node:fs'
import assert from 'node:assert/strict'
const lineage=JSON.parse(readFileSync(new URL('./development-lineage.json',import.meta.url),'utf8'))
export const desktopSchema=lineage.length
assert.ok(desktopSchema>=9)
lineage.forEach(([version,name,hash],i)=>{
  assert.equal(version,i+1)
  assert.match(name,/^[a-z0-9_]+$/u)
  assert.match(hash,/^[0-9a-f]{64}$/u)
})
export function verifyApplied(rows,version=desktopSchema) {
  assert.ok(Number.isInteger(version) && version>=4 && version<=desktopSchema)
  assert.deepEqual(rows,lineage.slice(0,version))
}
