import { desktopSchema, verifyApplied } from './development-lineage.mjs'
// Real Development 004 -> current desktop candidate. Never accepts paths to an owner project.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { lstat, readFile, readdir } from 'node:fs/promises'
import { basename, join } from 'node:path'

const expectedLegacy = '039792fa824f5336b586f8f6399f4ab0902432bc1a7c3cd92d5855f195aa7711'
const digest = async path => createHash('sha256').update(await readFile(path)).digest('hex')
const named = (p, role, name) => p.getByRole(role,{name,exact:true})
const btn = (p,name) => named(p,'button',name)
const longWait = {timeout: 100_000}

async function readProject(ctx, version) {
  const raw=await ctx.inspectDatabase([
    'import sys,sqlite3,json,hashlib,pathlib',
    'file=pathlib.Path(sys.argv[1])',
    'db=sqlite3.connect(file.as_uri()+"?mode=ro",uri=True)',
    'assert db.execute("PRAGMA application_id").fetchone()==(0x56535344,)',
    'assert db.execute("PRAGMA user_version").fetchone()==('+version+',)',
    'assert db.execute("PRAGMA integrity_check").fetchall()==[("ok",)]',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'versions=db.execute("select version,migration_name,checksum from schema_migrations where execution_state=\'applied\' order by version").fetchall()',
    'assert [v for v,_,_ in versions]==list(range(1,'+(version+1)+'))',
    'data={k:hashlib.sha256(repr(db.execute("select * from "+k+" order by rowid").fetchall()).encode()).hexdigest() for k in ["documents","content_blocks","document_items","document_sections","revisions"]}',
    'data["versions"]=versions',
    'data["receipts"]=dict(db.execute("select command_type,count(*) from command_receipts group by command_type"))',
    'data["work"]=db.execute("select id,name from works where deleted_at is null").fetchall()',
    ...(version>=6?['data["info"]=db.execute("select name,description,archived_at,revision from works").fetchall()',
      'data["lifecycle"]=db.execute("select lifecycle_state from revision_subjects where subject_type=\'work\'").fetchall()']:[]),
    'print(json.dumps(data))',
    'db.close()',
  ])
  const data=JSON.parse(raw)
  verifyApplied(data.versions,version)
  return data
}

function preserved(a,b) {
  for(const table of ['documents','content_blocks','document_items','document_sections','revisions']) {
    assert.equal(b[table],a[table],table+' changed during metadata operation')
  }
  assert.deepEqual(b.versions.slice(0,4),a.versions.slice(0,4))
}

export async function run(ctx,legacy) {
  assert.equal(ctx.evidence.mode,'upgrade-work')
  assert.equal(basename(ctx.root),'vss-writing-'+ctx.evidence.exercise)
  assert.equal(await digest(legacy),expectedLegacy)
  const original='　　远岸。先有稿，后有目录。\n\n003 → 004 → 新版。书页 🪶\n'
  const report=ctx.evidence.upgrade={legacy:expectedLegacy}
  await ctx.launch(legacy)
  await ctx.createProject()
  await ctx.draft().fill(original)
  await ctx.page.keyboard.press('Control+s')
  await ctx.page.locator('.save-state.clean').waitFor(longWait)
  await ctx.page.keyboard.press('Control+Alt+s')
  const name=named(ctx.page,'dialog','创建命名版本')
  await name.getByTestId('name-input').fill('升级前的原稿')
  await name.getByTestId('history-confirm').click()
  await name.waitFor({state:'hidden',...longWait})
  await ctx.closeWindow()
  await ctx.verifyFixture()
  const before=report.before=await readProject(ctx,4)
  assert.equal(before.work.length,1)
  const version4=report.source=await digest(ctx.database)
  const backups=join(ctx.location,'backups','pre-migration')
  const oldFolders=await readdir(backups)
  const marker=join(ctx.location,'project.vss-dev.json')
  const project=JSON.parse(await readFile(marker,'utf8')).project_id
  const registration=join(process.env.LOCALAPPDATA,'com.visualstorystudio.desktop.development','writer-v1','exercises',ctx.evidence.exercise,'bindings',project+'.dev-project.json')
  assert.ok(!(await lstat(registration)).isSymbolicLink())
  const signed=report.registration=await digest(registration)
  await ctx.pass('Candidate E created, saved and closed a bound 004 fixture with a named version')

  await ctx.launch()
  const upgrade=named(ctx.page,'dialog','升级开发项目')
  async function offer(){
    await ctx.folderDialog(ctx.page.getByRole('button',{name:/^打开项目/}),'打开 vss 项目文件夹',ctx.location)
    await upgrade.waitFor(longWait)
    assert.ok((await upgrade.textContent()).includes(ctx.location))
    assert.ok(await btn(upgrade,'备份并升级').isDisabled())
    assert.equal(await digest(ctx.database),version4)
  }
  await offer()
  await ctx.snap('upgrade-01-confirm')
  await btn(upgrade,'暂不升级').click()
  await upgrade.waitFor({state:'hidden'})
  assert.equal(await digest(ctx.database),version4)
  assert.deepEqual(await readdir(backups),oldFolders)
  await btn(ctx.page,'本机项目中心').click()
  const registry = named(ctx.page,'dialog','本机项目中心')
  const registered = registry.locator('[data-project-id="'+project+'"]')
  await registered.click()
  await btn(registry,'诊断项目').click()
  const diagnostic = named(registry,'region','诊断报告')
  await diagnostic.getByText('004',{exact:true}).waitFor(longWait)
  assert.equal(await digest(ctx.database),version4)
  assert.equal(await digest(registration),signed)
  await ctx.snap('upgrade-01-registered')
  await btn(registry,'打开项目').click()
  await upgrade.waitFor(longWait)
  await upgrade.getByRole('checkbox').check()
  await btn(upgrade,'备份并升级').click()
  await ctx.draft().waitFor(longWait)
  assert.equal(await ctx.draft().inputValue(),original)
  const upgraded=report.upgraded=await readProject(ctx,desktopSchema)
  preserved(before,upgraded)
  assert.deepEqual(before.receipts,upgraded.receipts)
  assert.equal(await digest(registration),signed)
  const extra=(await readdir(backups)).filter(p=>!oldFolders.includes(p))
  assert.equal(extra.length,1)
  const manifest=JSON.parse(await readFile(join(backups,extra[0],'manifest.json'),'utf8'))
  assert.equal(manifest.schema_version,4)
  assert.equal(manifest.backup_sha256,await digest(join(backups,extra[0],'database.sqlite')))
  report.preMigration=manifest.backup_sha256
  await ctx.snap('upgrade-02-ready')
  await ctx.pass('Cancel leaves database and backups untouched. Explicit migration preserves registration, content, history, receipts and verified source backup')

  await ctx.button('总览').click()
  const center=ctx.page.locator('.work-center')
  const item=center.locator('[data-work-id="'+before.work[0][0]+'"]')
  await btn(item,'编辑作品').click()
  const edit=named(ctx.page,'dialog','编辑作品')
  const title='潮声·第二稿'
  const description='写给回到码头的人。\n保留空行。\n\n第 1 版'
  await named(edit,'textbox','作品名称').fill(title)
  await named(edit,'textbox','作品简介').fill(description)
  await btn(edit,'保存修改').click()
  await edit.waitFor({state:'hidden',...longWait})
  await item.getByText(title,{exact:true}).waitFor()
  const find=named(center,'searchbox','搜索作品')
  await find.fill('没有命中')
  await center.getByText('没有匹配的作品。',{exact:true}).waitFor()
  await find.fill('码头')
  await item.waitFor()
  await ctx.snap('works-01-search')
  await btn(item,'归档').click()
  const archive=named(ctx.page,'dialog','归档作品')
  await btn(archive,'归档作品').click()
  await archive.waitFor({state:'hidden',...longWait})
  await btn(center,'已归档').click()
  await item.waitFor()
  const hidden=report.archived=await readProject(ctx,desktopSchema)
  preserved(before,hidden)
  assert.equal(hidden.info[0][1],description)
  assert.ok(hidden.info[0][2]>0)
  assert.deepEqual(hidden.lifecycle,[['archived']])
  await ctx.snap('works-02-archived')
  await ctx.closeWindow()

  await ctx.launch()
  await ctx.folderDialog(ctx.page.getByRole('button',{name:/^打开项目/}),'打开 vss 项目文件夹',ctx.location)
  const next=ctx.page.locator('.work-center')
  await btn(next,'已归档').click()
  const retired=next.locator('[data-work-id="'+before.work[0][0]+'"]')
  await btn(retired,'恢复').click()
  const restore=named(ctx.page,'dialog','恢复作品')
  await btn(restore,'恢复作品').click()
  await restore.waitFor({state:'hidden',...longWait})
  await btn(next,'活跃作品').click()
  await btn(retired,'打开').click()
  await ctx.draft().waitFor(longWait)
  assert.equal(await ctx.draft().inputValue(),original)
  await ctx.page.getByTestId('open-history').click()
  await ctx.page.getByTestId('history-pane').getByText('升级前的原稿',{exact:true}).first().waitFor()
  await ctx.snap('works-03-recovered')
  await ctx.closeWindow()
  const final=report.final=await readProject(ctx,desktopSchema)
  preserved(before,final)
  assert.deepEqual(final.lifecycle,[['active']])
  assert.equal(final.info[0][0],title)
  assert.equal(final.info[0][1],description)
  assert.equal(final.info[0][2],null)
  for(const type of ['work.rename','work.archive','work.restore'])assert.equal(final.receipts[type],1)
  assert.equal(await digest(registration),signed)
  assert.equal((await readdir(backups)).length,oldFolders.length+1)
  await ctx.pass('Search by description, rename, archive last work, reopen and restore preserve every content block, version and command identity')
}
