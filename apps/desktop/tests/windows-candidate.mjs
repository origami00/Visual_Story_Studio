// Windows x64 development verification only. No installation, repository writes,
// owner project paths, or use of the normal desktop profile.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { desktopSchema } from './development-lineage.mjs'

const mode=process.argv[2]??'--check'
assert.ok(['--check','--desktop'].includes(mode) && process.argv.length<=3,
  'Use node tests/windows-candidate.mjs [--check|--desktop]')
assert.equal(process.platform,'win32','Run on Windows, never a substitute desktop.')
assert.equal(process.arch,'x64')
assert.equal(process.versions.node,'22.19.0')
const root=fileURLToPath(new URL('../',import.meta.url))
const target='x86_64-pc-windows-msvc'
const cargoDir=join(root,'src-tauri','target')
// Keep the test-only Rust transport on the exact target already built and
// exercised by the native test pass. Otherwise Cargo builds a second host copy.
const env={...process.env,CARGO_BUILD_TARGET:target,CARGO_TARGET_DIR:cargoDir,RUSTUP_TOOLCHAIN:'1.100.0-'+target,
  CARGO_PROFILE_DEV_DEBUG:'0',CARGO_PROFILE_TEST_DEBUG:'0',CARGO_INCREMENTAL:'0'}
// A standalone synthetic probe must never stand in for this candidate's compiled service.
delete env.VSS_SERVICE_RUNNER
const evidence=mkdtempSync(join(tmpdir(),'vss-candidate-'))
const result={schema:desktopSchema,mode,platform:target,complete:false,checks:[]}
let step=0
function record() {
  const name=String(++step).padStart(3,'0')+'.json'
  writeFileSync(join(evidence,name),JSON.stringify(result,null,2),{flag:'wx'})
}
function run(program,args,read=false) {
  const label=[program,...args].join(' ')
  console.log('>',label)
  const started=Date.now()
  const child=spawnSync(program,args,{cwd:root,env,stdio:read?['ignore','pipe','inherit']:'inherit',
    encoding:'utf8',windowsHide:true})
  result.checks.push({command:label,status:child.status,durationMs:Date.now()-started})
  record()
  if(child.error)throw child.error
  assert.equal(child.status,0,label)
  return child.stdout?.trim()
}
console.log('Windows evidence',evidence)
const pnpm=(args,read)=>run('cmd.exe',['/d','/c','pnpm.cmd',...args],read)
assert.equal(pnpm(['--version'],true),'11.7.0')
assert.match(run('rustc',['--version'],true),/^rustc 1\.100\.0 /u)
pnpm(['install','--frozen-lockfile'])
pnpm(['typecheck'])
pnpm(['test'])
pnpm(['build'])
const manifest=['--manifest-path','src-tauri/Cargo.toml']
const build=[...manifest,'--locked','--target',target,'-j','2']
run('cargo',['fmt',...manifest,'--','--check'])
run('cargo',['clippy',...build,'--all-targets','--no-deps','--','-D','warnings'])
run('cargo',['test',...build])
run('cargo',['build',...build])
const exe=join(cargoDir,target,'debug','vss-desktop-dev.exe')
result.exeSha256=createHash('sha256').update(readFileSync(exe)).digest('hex')
console.log('Development EXE SHA-256',result.exeSha256)
run('node',['tests/cli-process.mjs',exe,result.exeSha256])
run('cargo',['test','--manifest-path','../../crates/migration-runner/Cargo.toml','--locked','--target',
  target,'--features','desktop-development-story','desktop_development::'])
// Studio's pipe fixture uses the toolchain default target, not the explicit
// EXE target directory above. Prewarm that exact invocation before its ready timer.
run('cargo',['test',...manifest,'--locked','--no-run','-j','2'])
run('node',['tests/studio-sqlite.mjs'])
run('node',['tests/studio-save-retry.mjs'])
run('node',['tests/studio-writing-resume.mjs'])
run('node',['tests/studio-line-jump.mjs'])
run('node',['tests/studio-writing-load.mjs'])
run('node',['tests/studio-draft-inbox.mjs'])
run('node',['tests/studio-replace-hits.mjs'])
run('node',['tests/backup-browse.mjs'])
run('node',['tests/project-center-flow.mjs'])
run('node',['tests/studio-structure.mjs'])
run('node',['tests/studio-worlds.mjs'])
run('node',['tests/studio-search.mjs'])
run('node',['tests/studio-search-node.mjs'])
run('node',['tests/studio-screenplay-search.mjs'])
run('node',['tests/studio-search-scene-fields.mjs'])
run('node',['tests/studio-search-story-fields.mjs'])
run('node',['tests/studio-search-chapters.mjs'])
run('node',['tests/studio-search-variants.mjs'])
run('node',['tests/studio-search-annotations.mjs'])
run('node',['tests/studio-search-panel.mjs'])
run('node',['tests/studio-search-resume.mjs'])
run('node',['tests/studio-search-resume-ime.mjs'])
run('node',['tests/studio-search-return.mjs'])
run('node',['tests/character-context.mjs'])
run('node',['tests/arcs-cross-work.mjs'])
run('node',['tests/narrative-diagnostics-studio.mjs'])
run('node',['tests/narrative-diagnostics-documents.mjs'])
run('node',['tests/narrative-diagnostics-clue-paths.mjs'])
run('node',['tests/studio-native-cleanup.mjs'])
run('node',['tests/temporal-proof.mjs'])
run('node',['tests/studio-work-relations.mjs'])
run('node',['tests/semantic-work-relations.mjs'])
run('node',['tests/search-linked-media.mjs'])
run('node',['tests/studio-prompt-task.mjs'])
run('node',['tests/studio-workspaces.mjs'])
run('node',['tests/layout-recovery.mjs'])
run('node',['tests/layout-concurrency.mjs'])
run('node',['tests/workspace-panel-recovery.mjs'])
run('node',['tests/workspace-handoff.mjs'])
run('node',['tests/workspace-transfer.mjs'])
run('node',['tests/layout-exchange.mjs'])
run('node',['tests/studio-commands.mjs'])
run('node',['tests/studio-dialog-loading.mjs'])
run('node',['tests/studio-shell-loading.mjs'])
run('node',['tests/studio-linked-view.mjs'])
run('node',['tests/temporal-calendars.mjs'])
run('node',['tests/temporal-scales.mjs'])
run('node',['tests/world-history.mjs'])
run('node',['tests/annotations-sqlite-ui.mjs'])
run('node',['tests/studio-creative.mjs'])
run('node',['tests/studio-document-tools.mjs'])
run('node',['tests/studio-extension-review.mjs'])
run('node',['tests/studio-interchange-fidelity.mjs'])
run('node',['tests/studio-assembly.mjs'])
run('node',['tests/studio-node-script.mjs'])
run('node',['tests/studio-node-script-lifecycle.mjs'])
run('node',['tests/studio-node-writing-navigation.mjs'])
run('node',['tests/studio-script-cast.mjs'])
run('node',['tests/studio-advanced.mjs'])
run('node',['tests/studio-history-pack.mjs'])
run('node',['tests/preservation-compare-flow.mjs'])
run('node',['tests/studio-variant-lineage.mjs'])
run('node',['tests/studio-variant-origins.mjs'])
run('node',['tests/studio-primary-history.mjs'])
run('node',['tests/studio-analysis.mjs'])
run('node',['tests/curve-evidence.mjs'])
run('node',['tests/studio-curve-comparison.mjs'])
run('node',['tests/events-path.mjs'])
run('node',['tests/timelines-indirect.mjs'])
run('node',['tests/studio-media.mjs'])
run('node',['tests/studio-story-assets.mjs'])
run('node',['tests/studio-asset-restore.mjs'])
run('node',['tests/studio-story-path.mjs'])
run('node',['tests/studio-batch-revert.mjs'])
run('node',['tests/studio-batch-activity.mjs'])
run('node',['tests/studio-atlas-climate.mjs'])
run('node',['tests/atlas-geometry.mjs'])
run('node',['tests/atlas-roads.mjs'])
run('node',['tests/studio-playback.mjs'])
run('node',['tests/studio-boards.mjs'])
run('node',['tests/studio-board-references.mjs'])
run('node',['tests/studio-shot-review.mjs'])
run('node',['tests/studio-shot-source-review.mjs'])
run('node',['tests/studio-shot-review-video.mjs'])
run('node',['tests/studio-edit-exchange.mjs'])
run('node',['tests/studio-board-handoff.mjs'])
run('node',['tests/studio-shot-review-evidence.mjs'])
run('node',['tests/studio-shot-production-queue.mjs'])
run('node',['tests/studio-shot-subtitles.mjs'])
run('node',['tests/studio-shot-assembly.mjs'])
// Both modes must run the real embedded browser. Picker, print and editing
// scenarios additionally require an interactive desktop and a fixed NTFS drive.
const scenarios=['webview']
if(mode==='--desktop') scenarios.push('core','editing','chapters','chapter-failure','chapter-layout','workspace-windows','cli-inspect','cli-batch-edit','cli-chapter-structure',
  'history-structure','history-recovery','backup','export','export-scale','export-pdf')
for(const scenario of scenarios) {
  const before=new Set(readdirSync(evidence))
  run('node',['tests/writing-smoke.mjs',exe,evidence,'--'+scenario])
  const newRuns=readdirSync(evidence).filter(n=>!before.has(n)&&/^vss-writing-[0-9a-f-]{36}$/u.test(n))
  assert.equal(newRuns.length,1)
  const folder=join(evidence,newRuns[0])
  const report=JSON.parse(readFileSync(join(folder,'results.json'),'utf8'))
  assert.equal(report.complete,true)
  assert.equal(report.mode,scenario)
  assert.equal(report.exeSha256,result.exeSha256)
  if(scenario==='webview') {
    assert.equal(report.projectCenter,true)
    assert.equal(report.nativeClose,true)
    assert.deepEqual(report.ipc,{listProjects:0,registeredProjects:0,invalidRegistrations:0})
    assert.equal(report.launches.length,1)
    assert.equal(report.exits.length,1)
    const launch=report.launches[0]
    assert.equal(launch.sha256,result.exeSha256)
    assert.equal(launch.bindingsEmpty,true)
    assert.ok(launch.webviewPid>0 && Number(launch.hwnd)>0)
    assert.equal(launch.transport,'webview2-controller')
    assert.equal(launch.debugPort,0)
    assert.ok(launch.webview.width>0 && launch.webview.height>0 && launch.webview.scale>0)
    assert.match(launch.webview.agent,/^(?:Edg|Chrome)\/[0-9.]+$/u)
    assert.equal(launch.userDataRoot,'exercise-profile')
    assert.equal(report.exits[0].pid,launch.pid)
    assert.equal(report.exits[0].code,0)
    assert.equal(report.exits[0].signal,null)
    result.webview={profile:launch.userDataRoot,agent:launch.webview.agent,
      isolatedCatalog:true,projectCenter:true,normalExit:true}
    console.log('Passed native EXE + WebView2',JSON.stringify(result.webview))
  }
  if(scenario==='export') {
    const manifest=join(folder,'export-manifest.json')
    const verification=run('python',['-X','utf8','-I','-B','tests/verify-export.py',manifest],true)
    JSON.parse(verification)
    writeFileSync(join(folder,'export-verification.json'),verification+'\n',{flag:'wx'})
  }
  if(scenario==='backup')run('python',['-X','utf8','-I','-B','tests/verify-backup.py',folder])
}
result.complete=true
record()
console.log('Passed',mode,'schema',desktopSchema,'evidence',evidence)
