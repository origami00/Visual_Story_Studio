// Real Windows native service binaries from #78 and the checked-out candidate.
// The synthesized profile and data are owned by this process and never published.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import {
  appendFileSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync,
  rmSync, statSync, writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const LEGACY = '5a69299585a5d54dac89ccf48ea2858d44f4b632'
const target = 'x86_64-pc-windows-msvc'
assert.equal(process.platform, 'win32')
assert.equal(process.arch, 'x64')
assert.equal(process.versions.node, '22.19.0')
assert.equal(process.argv.length, 4, 'Use: node tests/windows-upgrade-services.mjs <legacy checkout> <candidate SHA>')
const candidate = fileURLToPath(new URL('../../../', import.meta.url))
const [legacyArg, candidateCommit] = process.argv.slice(2)
assert.match(candidateCommit, /^[0-9a-f]{40}$/u)
assert.notEqual(candidateCommit, LEGACY)
const legacy = resolve(legacyArg)

function run(program, args, cwd, { env=process.env, read=false }={}) {
  const child = spawnSync(program, args, {
    cwd, env, encoding:'utf8', windowsHide:true, timeout:1_500_000,
    maxBuffer:32*1024*1024, stdio:read?['ignore','pipe','inherit']:'inherit',
  })
  if (child.error) throw child.error
  assert.equal(child.status, 0, `${program} ${args[0]}\n${child.stdout?.slice(-3000)??''}`)
  return child.stdout?.trim()
}

for (const [tree, commit] of [[legacy, LEGACY],[candidate, candidateCommit]]) {
  assert.equal(run('git',['rev-parse','--show-prefix'],tree,{read:true}), '')
  assert.equal(run('git',['rev-parse','HEAD'],tree,{read:true}),commit)
  assert.equal(run('git',['status','--porcelain','--untracked-files=no'],tree,{read:true}),'')
}

const token = randomUUID()
const root = join(tmpdir(), 'vss-upgrade-services-'+token)
mkdirSync(root)
const build = mkdtempSync(join(tmpdir(),'vss-upgrade-build-'))
const candidateApp = join(candidate,'apps','desktop')
const oldTree = join(build,'legacy')
const oldApp = join(oldTree,'apps','desktop')
const env = {
  ...process.env, TEMP:tmpdir(), TMP:tmpdir(), RUSTUP_TOOLCHAIN:'1.100.0-'+target,
  CARGO_PROFILE_DEV_DEBUG:'0', CARGO_PROFILE_TEST_DEBUG:'0', CARGO_INCREMENTAL:'0',
}

function hash(path) {
  const stat = statSync(path)
  assert.ok(stat.isFile() && stat.nlink===1)
  return createHash('sha256').update(readFileSync(path)).digest('hex')
}

function compile(app, buildName) {
  const pnpm = args => run('cmd.exe',['/d','/c','pnpm.cmd',...args],app,{env,read:args[0]==='--version'})
  assert.equal(pnpm(['--version']),'11.7.0')
  pnpm(['install','--frozen-lockfile'])
  pnpm(['build'])
  const events=run('cargo',['test','--no-run','--locked','--target',target,'-j','2',
    '--manifest-path','src-tauri/Cargo.toml','--message-format=json'],app,
  {env:{...env,CARGO_TARGET_DIR:join(build,buildName)},read:true})
  const tests=events.split('\n').map(line=>JSON.parse(line))
    .filter(event=>event.reason==='compiler-artifact' && event.target.name==='vss-desktop-dev'
      && event.profile.test && event.executable)
  assert.equal(tests.length,1,'expected exactly one desktop native test executable')
  return tests[0].executable
}

function execute(exe, sha256, name, { ignored=true }={}) {
  assert.equal(hash(exe),sha256)
  const output=run(exe,[...(ignored?['--ignored']:[]),'--exact',name,'--nocapture'],root,
    {env:{...env,VSS_UPGRADE_TEST_TOKEN:token},read:true})
  assert.ok(output.includes(`test ${name} ... ok`) && output.includes('1 passed'), output)
  console.log(output)
  assert.equal(hash(exe),sha256)
}

function preservedFiles(path) {
  return Object.fromEntries(readdirSync(path,{withFileTypes:true})
    .sort((a,b)=>a.name.localeCompare(b.name)).flatMap(entry=>{
      const file=join(path,entry.name)
      assert.ok(entry.isDirectory() || entry.isFile(), 'unexpected redirected test file')
      if (entry.isFile()) return [[entry.name,hash(file)]]
      return Object.entries(preservedFiles(file)).map(([name,sha])=>[entry.name+'/'+name,sha])
    }))
}

try {
  writeFileSync(join(root,'challenge'),token,{flag:'wx'})
  mkdirSync(oldTree)
  const archive=join(build,'legacy.tar')
  run('git',['archive','--format=tar','--output='+archive,LEGACY,'--','apps/desktop','crates/migration-runner'],legacy)
  run('tar.exe',['-xf',archive],oldTree)
  const legacySource=join(oldApp,'src-tauri','src')
  const support=join(candidateApp,'tests','upgrade-service-support.rs')
  copyFileSync(support,join(legacySource,'upgrade_service_support.rs'))
  copyFileSync(join(candidateApp,'tests','upgrade-service-legacy.rs'),join(legacySource,'upgrade_service_legacy.rs'))
  appendFileSync(join(legacySource,'main.rs'),'\n#[cfg(all(test, windows))]\nmod upgrade_service_legacy;\n')

  // Compile both first. The temporary overlay adds only a unit-test module,
  // and neither test binary needs the GUI or access to a normal app profile.
  const oldExe=compile(oldApp,'legacy-target')
  const oldSha=hash(oldExe)
  const currentExe=compile(candidateApp,'candidate-target')
  const currentSha=hash(currentExe)
  assert.notEqual(currentSha,oldSha)
  execute(oldExe,oldSha,'upgrade_service_legacy::create_source')
  const seed=JSON.parse(readFileSync(join(root,'source.json'),'utf8'))
  execute(currentExe,currentSha,'host::management::upgrade_exercise::upgrade_and_restore_copy')
  execute(currentExe,currentSha,
    'project::backup::schema027_tests::upgrade::populated_schema027_protects_layout_notes_and_shot_sources_across_upgrade_and_offline_restore',
    {ignored:false})
  assert.equal(hash(join(root,'bindings',seed.project+'.dev-project.json')),seed.binding_sha)
  assert.notEqual(hash(join(root,'project','data','project.sqlite3')),seed.database_sha)
  const before=Object.fromEntries(['project','bindings','offline-004'].map(name=>[name,preservedFiles(join(root,name))]))
  execute(oldExe,oldSha,'upgrade_service_legacy::refuse_upgraded_and_unregistered_copy')
  const after=Object.fromEntries(['project','bindings','offline-004'].map(name=>[name,preservedFiles(join(root,name))]))
  assert.deepEqual(after,before)
  assert.equal(run('git',['rev-parse','HEAD'],legacy,{read:true}),LEGACY)
  assert.equal(run('git',['status','--porcelain','--untracked-files=no'],legacy,{read:true}),'')
  assert.ok(basename(dirname(oldExe))==='deps' && basename(dirname(currentExe))==='deps')
  console.log(JSON.stringify({
    mode:'windows-native-upgrade-services', legacyCommit:LEGACY, candidateCommit,
    legacyTestExeSha256:oldSha, candidateTestExeSha256:currentSha,
    preservedFiles:Object.values(before).reduce((total,group)=>total+Object.keys(group).length,0), complete:true,
    populated027Preservation:true,
  }))
} finally {
  rmSync(root,{recursive:true,force:true})
  rmSync(build,{recursive:true,force:true})
}
