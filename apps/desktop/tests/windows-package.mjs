// Runs on Windows with a clean source checkout. Everything is staged under
// a one-use test directory. No release, installer or real projects are touched.
import assert from 'node:assert/strict'
import {spawnSync} from 'node:child_process'
import {createHash} from 'node:crypto'
import {mkdtempSync,readFileSync,readdirSync,mkdirSync,writeFileSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {isAbsolute,join} from 'node:path'
import {fileURLToPath} from 'node:url'
import {desktopSchema} from './development-lineage.mjs'

assert.equal(process.platform,'win32')
assert.equal(process.arch,'x64')
const root=fileURLToPath(new URL('../../../',import.meta.url))
const desktop=join(root,'apps','desktop')
const commit=process.argv[2]
assert.match(commit,/^[0-9a-f]{40}$/u)
const output=process.argv[3]
assert.ok(process.argv.length===3 || (process.argv.length===4 && isAbsolute(output)))
const probe=mkdtempSync(join(tmpdir(),'vss-zip-check-'))
const archive=join(probe,'vss-development.zip')
const destination=join(probe,'portable')
const hash=file=>createHash('sha256').update(readFileSync(file)).digest('hex')
function run(program,args,json=false){
  const result=spawnSync(program,args,{cwd:root,encoding:'utf8',windowsHide:true,
    stdio:['ignore',json?'pipe':'inherit','inherit'],timeout:50*60*1000})
  if(result.error)throw result.error
  assert.equal(result.signal,null)
  assert.equal(result.status,0,program+' '+args[0])
  if(json)return JSON.parse(result.stdout)
}
const tool=(...args)=>run('python',['-X','utf8','-B',join(desktop,'tools','windows-portable.py'),...args],true)
const build=tool('build','--commit',commit,'--out',archive)
const archiveSha256=hash(archive)
assert.equal(build.archiveSha256,archiveSha256)
const verify=tool('verify',archive,'--commit',commit,'--sha256',archiveSha256)
assert.deepEqual(verify,build)
assert.equal(verify.manifest.sourceCommit,commit)
assert.equal(verify.manifest.schema.openVersion,desktopSchema)
const exeSha256=verify.manifest.executable.sha256
const receipt={commit,archiveSha256,exeSha256,schema:desktopSchema}
console.log('Verified unsigned Development archive',JSON.stringify(receipt))
mkdirSync(destination)
tool('init',destination)
assert.deepEqual(tool('stage',destination,archive,'--sha256',archiveSha256),verify)
const activation=tool('activate',destination,archiveSha256)
assert.equal(activation.active,archiveSha256)
assert.equal(activation.previous,null)
const active=tool('current',destination)
assert.deepEqual(active.manifest,verify.manifest)
assert.equal(active.executable,activation.executable)
assert.equal(hash(active.executable),exeSha256)
run(process.execPath,[join(desktop,'tests','cli-process.mjs'),active.executable,exeSha256])
run(process.execPath,[join(desktop,'tests','writing-smoke.mjs'),active.executable,probe,'--webview'])
const files=readdirSync(probe).filter(name=>/^vss-writing-[0-9a-f-]{36}$/u.test(name))
assert.equal(files.length,1)
const evidence=JSON.parse(readFileSync(join(probe,files[0],'results.json'),'utf8'))
assert.equal(evidence.complete,true)
assert.equal(evidence.mode,'webview')
assert.equal(evidence.exeSha256,exeSha256)
assert.equal(evidence.launches.length,1)
assert.equal(evidence.exits.length,1)
assert.equal(evidence.launches[0].pid,evidence.exits[0].pid)
assert.equal(evidence.exits[0].code,0)
assert.equal(evidence.projectCenter,true)
assert.equal(evidence.nativeClose,true)
assert.equal(hash(archive),archiveSha256)
assert.deepEqual(tool('current',destination),active)
writeFileSync(join(probe,'verified.json'),JSON.stringify(receipt,null,2)+'\n',{flag:'wx'})
console.log('Passed staged Development EXE, CLI and WebView2',JSON.stringify(receipt))

// Export only the tested bytes and a path-free proof, never the exercise
// directory, credentials, machine profile or generated project folders.
if(output){
  const launch=evidence.launches[0]
  assert.equal(launch.transport,'webview2-controller')
  assert.equal(launch.debugPort,0)
  assert.equal(launch.bindingsEmpty,true)
  assert.equal(launch.sha256,exeSha256)
  assert.deepEqual(evidence.ipc,{listProjects:0,registeredProjects:0,invalidRegistrations:0})
  const proof={...receipt,cli:true,projectCenter:evidence.projectCenter,
    nativeClose:evidence.nativeClose,webview:evidence.webview,transport:launch.transport,
    debugPort:launch.debugPort,ipc:evidence.ipc,exitCode:evidence.exits[0].code}
  mkdirSync(output)
  const dest=join(output,'candidate.zip')
  writeFileSync(dest,readFileSync(archive),{flag:'wx'})
  assert.equal(hash(dest),archiveSha256)
  writeFileSync(join(output,'verified.json'),JSON.stringify(proof,null,2)+'\n',{flag:'wx'})
  console.log('Exact Windows build verified',JSON.stringify(proof))
}
