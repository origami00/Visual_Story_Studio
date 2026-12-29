import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, lstatSync, readdirSync, realpathSync } from 'node:fs'
import { join } from 'node:path'

// Confine the independent reader to the child's single disposable database.
// Refuse redirected directories, hard links or a different file on reopen.
export function reader(root) {
  const files = readdirSync(root,{withFileTypes:true}).filter(e=>e.isDirectory())
    .map(e=>join(root,e.name,'data','project.sqlite3')).filter(file=>existsSync(file))
  assert.equal(files.length,1)
  const [file]=files
  const identity=lstatSync(file,{bigint:true})
  return lines=>{
    const stat=lstatSync(file,{bigint:true})
    assert.ok(stat.isFile() && stat.nlink===1n)
    assert.deepEqual([stat.dev,stat.ino],[identity.dev,identity.ino])
    assert.equal(realpathSync(file),file)
    return execFileSync(process.platform==='win32'?'python':'python3',
      ['-I','-B','-c',lines.join('\n'),file],{encoding:'utf8',timeout:30000,windowsHide:true}).trim()
  }
}
