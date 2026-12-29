// The only database this driver can address belongs to this one-use fixture.
// Take a real SQLite writer reservation in a separate process. No fault injection,
// browser database protocol, user-supplied path or Windows UI simulation of a lock.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtempSync, readdirSync, rmdirSync, lstatSync, existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { runStudio } from './studio-native.mjs'

const python = process.platform === 'win32' ? 'python' : 'python3'
const prior = '　旧车票还在。\n\n“到哪儿？”'
const next = prior + '\n“𠮷川站。”🚉'
const final = next + '\n\n她接过找零钱的纸袋。'
let busy = false
const prelude = [
  'import json,pathlib,sqlite3,sys',
  'file=pathlib.Path(sys.argv[1])',
  'db=sqlite3.connect(file.as_uri()+"?mode="+sys.argv[2],uri=True,timeout=5)',
  'assert db.execute("PRAGMA application_id").fetchone()==(0x56535344,)',
  'assert db.execute("SELECT id,name FROM projects").fetchall()==[(sys.argv[3],"合成事件项目")]',
  'assert db.execute("SELECT DISTINCT project_id,environment_id FROM command_receipts").fetchall()==[(sys.argv[3],"development")]',
]
function read(file, id) {
  const script = [...prelude,
    'assert db.execute("PRAGMA integrity_check").fetchall()==[("ok",)]',
    'assert db.execute("PRAGMA foreign_key_check").fetchall()==[]',
    '(rev,body),=db.execute("""SELECT d.revision,b.content_json FROM documents d',
    ' JOIN document_items i ON i.document_id=d.id',
    ' JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.deleted_at IS NULL""")',
    'buffers=[json.loads(r[0])["text"] for r in db.execute("SELECT buffer_json FROM save_checkpoints WHERE status=\'available\'")]',
    'count=db.execute("SELECT count(*) FROM command_receipts WHERE command_type=\'chapter.save\'").fetchone()[0]',
    'print(json.dumps([rev,json.loads(body)["text"],buffers,count]))',
    'db.close()',
  ]
  return JSON.parse(execFileSync(python, ['-I', '-c', script.join('\n'), file, 'ro', id], {timeout:15000}))
}
async function whileReserved(file, id, operation) {
  const script = [...prelude,'db.execute("BEGIN IMMEDIATE")','print("held",flush=True)',
    'sys.stdin.readline()','db.rollback()','db.close()']
  const lock = spawn(python,['-I','-c',script.join('\n'),file,'rw',id], {stdio:['pipe','pipe','inherit'],timeout:60000})
  const exit = once(lock,'close')
  try {
    const first = await Promise.race([once(lock.stdout,'data'),exit])
    assert.equal(String(first[0]).trim(),'held')
    await operation()
    assert.equal(lock.exitCode,null)
  } finally {
    lock.stdin.end()
    const [code] = await exit
    assert.equal(code,0)
  }
}
const folder = mkdtempSync(resolve(tmpdir(), 'vss-contention-'))
try {
  await runStudio(async ({page, request, open}) => {
    const [{id}] = (await request('list_projects',{})).value
    const files = readdirSync(folder,{withFileTypes:true}).filter(e=>e.isDirectory())
      .map(e=>join(folder,e.name,'data','project.sqlite3')).filter(file=>existsSync(file))
    assert.equal(files.length,1)
    const [file] = files
    assert.ok(lstatSync(file).isFile())
    const input = page.getByRole('textbox',{name:'正文',exact:true})
    const button = name => page.getByRole('button',{name,exact:true})
    const disk = () => read(file,id)
    const [base,,,saves] = disk()
    await input.fill(prior)
    await input.press('Control+s')
    await page.locator('.save-state.clean').waitFor()
    assert.deepEqual(disk(),[base+1,prior,[],saves+1])
    const closeAfter = async text => {
      await input.dispatchEvent('compositionstart')
      await input.fill(text)
      await input.evaluate(el=>{
        el.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true,data:el.value.split('\n').at(-1)}))
        window.synthetic.close()
      })
    }
    await whileReserved(file,id,async()=>{
      await closeAfter(next)
      await page.getByRole('dialog',{name:'正文还没有保存',exact:true}).waitFor()
      assert.equal(busy,true)
      assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
      assert.equal(await input.inputValue(),next)
      assert.deepEqual(disk(),[base+1,prior,[],saves+1])
    })
    await button('继续编辑').click()
    await page.getByTestId('checkpoint-ready').waitFor()
    assert.deepEqual(disk(),[base+1,prior,[next],saves+1])
    await button('重试').click()
    await page.locator('.save-state.clean').waitFor()
    assert.deepEqual(disk(),[base+2,next,[],saves+2])
    await open()
    assert.equal(await input.inputValue(),next)
    await closeAfter(final)
    await page.waitForFunction(()=>window.synthetic.closed)
    assert.deepEqual(disk(),[base+3,final,[],saves+3])
    await open()
    assert.equal(await input.inputValue(),final)
    assert.deepEqual(disk(),[base+3,final,[],saves+3])
    console.log('PASS external SQLite writer, blocked exit, staged draft, one committed revision on retry, immediate close and two reopens')
  }, {
    serviceTemp: folder,
    startupTimeoutMs: 900000,
    timeoutMs: 25000,
    expectedError(cmd, code) {
      if (cmd !== 'save_document' || code !== 'PROJECT_BUSY' || busy) return false
      busy = true
      return true
    },
  })
} finally {
  // Rust owns its temporary project. Never recursively delete unexpected files.
  if (!readdirSync(folder).length) rmdirSync(folder)
}
