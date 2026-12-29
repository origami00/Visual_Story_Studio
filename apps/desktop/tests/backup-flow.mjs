import { desktopSchema } from './development-lineage.mjs'
// P0-06-BACKUP / G01. writing-smoke creates this one UUID exercise, launches
// the native process and owns its lifecycle. All UI operations use this page.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { lstat, mkdir, readFile, readdir, realpath, writeFile } from 'node:fs/promises'
import { basename, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'
import { readDisk } from './history-flow.mjs'

const runFile = promisify(execFile)
const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/
const hash = data => createHash('sha256').update(data).digest('hex')
const backupTitle = '选择备份保存文件夹'
const verifyTitle = '选择待校验的备份文件夹'
const restoreTitle = '选择恢复副本保存文件夹'
const imageName = '样本素材/校样.png'
const binaryName = '样本素材/校验附件.bin'
const savedText = '　　潮退了。🪶\n\n𠮷野把 e\u0301 写在船票背面。\n'
const finalText = savedText + '备份前最后一行，English & <雨>。  '
const button = (scope, name) => scope.getByRole('button', { name, exact: true })
const panel = ctx => ctx.page.getByRole('dialog', { name: '项目备份与恢复', exact: true })
const normal = path => path.replace(/^\\\\\?\\/, '').toLowerCase()
const create = (path, bytes) => writeFile(path, bytes, { flag: 'wx' })

async function identity(path, directory) {
  const stat = await lstat(path, { bigint: true })
  assert.ok(!stat.isSymbolicLink() && (directory ? stat.isDirectory() : stat.isFile() && stat.nlink === 1n))
  assert.equal(normal(await realpath(path)), normal(path))
  return String(stat.dev) + '/' + stat.ino
}

async function bytes(path) {
  const pinned = await identity(path, false)
  const data = await readFile(path)
  assert.equal(await identity(path, false), pinned)
  return data
}

async function start(ctx) {
  await ctx.launch()
  const launch = ctx.evidence.launches.at(-1)
  if (!launch.hwnd) {
    const output = await ctx.nativeControl('identify').completed
    const match = /FIXTURE (\d+) (\d+) (\d+) (\d+)/.exec(output)
    assert.ok(match && Number(match[1]) === launch.pid && Number(match[2]) > 0)
    Object.assign(launch, { hwnd: match[2], dpi: Number(match[3]), startTicks: match[4] })
  }
}

async function registration(ctx) {
  await ctx.verifyFixture()
  const marker = JSON.parse(await bytes(join(ctx.location, 'project.vss-dev.json')))
  assert.equal(marker.format, 'vss.desktop.writing.development')
  assert.match(marker.project_id, uuid)
  // Read only the single record from this just-created UUID's Development
  // exercise. Do not enumerate the normal profile, recents or other exercises.
  const folder = join(process.env.LOCALAPPDATA, 'com.visualstorystudio.desktop.development',
    'writer-v1', 'exercises', ctx.evidence.exercise, 'bindings')
  await identity(folder, true)
  const record = await bytes(join(folder, marker.project_id + '.dev-project.json'))
  const binding = JSON.parse(record)
  assert.equal(binding.id, marker.project_id)
  assert.equal(normal(binding.path), normal(ctx.location))
  assert.equal(normal(binding.database), normal(ctx.database))
  return { projectId: marker.project_id, sha256: hash(record) }
}

async function idle(modal) {
  await button(modal, '刷新').and(modal.locator(':enabled')).waitFor({ timeout: 90000 })
}

async function openPanel(ctx) {
  await ctx.page.getByTestId('open-backup').click()
  const modal = panel(ctx)
  await idle(modal)
  assert.equal(await modal.getByRole('alert').count(), 0)
  assert.equal(await modal.locator('.backup-project').textContent(), '章节试写')
  return modal
}

async function closePanel(modal) {
  await button(modal, '关闭').click()
  await modal.waitFor({ state: 'hidden' })
}

async function completed(modal, prefix, path) {
  const status = modal.getByRole('status').filter({ hasText: prefix + ' · ' })
  await status.waitFor({ timeout: 90000 })
  await idle(modal)
  const value = await status.textContent()
  assert.ok(value.startsWith(prefix + ' · '))
  assert.equal(normal(value.slice((prefix + ' · ').length)), normal(path))
  assert.equal(await modal.getByRole('alert').count(), 0)
}

async function entry(modal, path, { verified = true } = {}) {
  await idle(modal)
  const row = modal.locator('.backup-entries li')
  assert.equal(await row.count(), 1)
  assert.equal(await row.getByRole('option').getAttribute('aria-selected'), 'true')
  assert.equal(normal(await row.locator('.backup-row-path').textContent()), normal(path))
  assert.equal(await row.locator('.backup-verification').textContent(), verified ? '校验通过' : '尚未校验')
  const details = modal.getByRole('region', { name: '备份详情' })
  assert.equal(normal(await details.locator('.backup-path').textContent()), normal(path))
  assert.equal(await button(details, '还原到独立位置').isEnabled(), verified)
  assert.ok(await button(details, '校验').isEnabled())
  return details
}

async function child(parent, prefix, sentinel) {
  await identity(parent, true)
  const files = (await readdir(parent)).filter(name => name !== sentinel)
  assert.equal(files.length, 1)
  assert.ok(files[0].startsWith(prefix))
  assert.match(files[0].slice(prefix.length), uuid)
  const path = join(parent, files[0])
  await identity(path, true)
  return path
}

async function sentinels(ctx) {
  const first = await bytes(join(ctx.root, '已有内容', 'unrelated.txt'))
  const second = await bytes(join(ctx.exportsDir, '原有说明.txt'))
  assert.equal(first.toString('utf8'), 'must remain unchanged')
  assert.equal(second.toString('utf8'), '保留原有内容。')
  return [hash(first), hash(second)]
}

async function prepare(ctx) {
  await ctx.createProject()
  await ctx.verifyFixture()
  const evidence = ctx.evidence.backup
  evidence.registration = await registration(ctx)
  await ctx.draft().fill(savedText)
  await ctx.page.keyboard.press('Control+s')
  await ctx.page.locator('.save-state.clean:enabled').waitFor()
  await ctx.page.getByTestId('open-history').click()
  await ctx.page.getByTestId('history-name').click()
  const naming = ctx.page.getByRole('dialog', { name: '创建命名版本', exact: true })
  await naming.getByTestId('name-input').fill('备份前校样')
  await naming.getByTestId('history-confirm').click()
  await naming.waitFor({ state: 'hidden' })
  await ctx.page.getByTestId('open-history').click()
  await ctx.page.getByTestId('history-pane').waitFor({ state: 'hidden' })
  // Preserve a real PNG of the synthetic editor and a nested empty directory.
  // The binary payload also gives the native verification a cancellation window.
  await ctx.snap('backup-01-editor')
  const png = await bytes(join(ctx.root, 'backup-01-editor.png'))
  assert.equal(png.subarray(0, 8).toString('hex'), '89504e470d0a1a0a')
  await mkdir(join(ctx.location, '样本素材'))
  await mkdir(join(ctx.location, '样本素材', '空目录'))
  await create(join(ctx.location, imageName), png)
  await create(join(ctx.location, binaryName), Buffer.alloc(16 * 1024 * 1024, 0x56))
  await identity(ctx.exportsDir, true)
  await create(join(ctx.exportsDir, '原有说明.txt'), '保留原有内容。')
  evidence.sentinels = await sentinels(ctx)
  evidence.pngSha256 = hash(png)
  await ctx.draft().press('Control+End')
  await ctx.page.keyboard.insertText(finalText.slice(savedText.length))
  const state = await ctx.page.locator('.save-state').getAttribute('class')
  assert.match(state, /\b(dirty|saving)\b/)
  const modal = await openPanel(ctx)
  await modal.locator('.backup-empty').waitFor()
  const source = await readDisk(ctx)
  assert.equal(source.chapters.length, 1)
  assert.equal(source.chapters[0].text, finalText)
  assert.equal(source.versions.find(v => v.summary?.name === '备份前校样')?.snapshot.targetBody.text, savedText)
  evidence.pendingState = state
  evidence.textSha256 = hash(finalText)
  evidence.sourceSha256 = hash(await bytes(ctx.database))
  evidence.versionCount = source.versions.length
  evidence.receiptCount = source.receipts.length
  return { modal, source }
}

async function unchanged(ctx, label) {
  const evidence = ctx.evidence.backup
  assert.deepEqual(await registration(ctx), evidence.registration)
  assert.deepEqual(await sentinels(ctx), evidence.sentinels)
  const db = hash(await bytes(ctx.database))
  assert.equal(db, evidence.sourceSha256, label)
  assert.equal(hash(await bytes(join(ctx.location, imageName))), evidence.pngSha256)
  evidence.reads.push({ label, databaseSha256: db, at: new Date().toISOString() })
}

async function makeBackup(ctx, modal) {
  const target = join(ctx.root, '已有内容')
  const save = button(modal, '立即备份')
  await ctx.folderDialog(save, backupTitle)
  await idle(modal)
  assert.deepEqual(await readdir(target), ['unrelated.txt'])
  assert.equal(await modal.locator('.backup-entries li').count(), 0)
  assert.equal(await modal.getByRole('alert').count(), 0)
  await ctx.folderDialog(save, backupTitle, target)
  await modal.getByRole('status').filter({ hasText: '备份完成 · ' }).waitFor({ timeout: 90000 })
  const bundle = await child(target, 'vss-backup-', 'unrelated.txt')
  await completed(modal, '备份完成', bundle)
  const index = await bytes(join(bundle, 'backup.json'))
  const manifest = JSON.parse(index)
  assert.equal(manifest.format, 'vss.development.preservation.v1')
  assert.equal(manifest.schema, desktopSchema)
  assert.equal(manifest.projectId, ctx.evidence.backup.registration.projectId)
  assert.equal(basename(bundle), 'vss-backup-' + manifest.id)
  const row = await entry(modal, bundle)
  const facts = await row.locator('small').getAttribute('title')
  assert.equal(Number(facts.replace(/\D/g, '')), manifest.files.reduce((sum, file) => sum + file.bytes, 0))
  const record = ctx.evidence.backup
  record.bundle = basename(bundle)
  record.manifestSha256 = hash(index)
  record.snapshotSha256 = hash(await bytes(join(bundle, 'project', 'data', 'project.sqlite3')))
  await ctx.snap('backup-02-manual')
  await unchanged(ctx, 'manual')
  await closePanel(modal)
  await ctx.pass('A pending final line and named version are stored. Cancelled picker creates nothing; manual backup is listed and preserves both sentinels')
  return bundle
}

// Cancel the UI's re-verification job, preserving the only complete snapshot.
// Arm before clicking to remove the extra CDP round trip on a fast machine.
async function cancelVerification(modal) {
  await button(modal, '校验').evaluate(start => new Promise((resolve, reject) => {
    const panel = start.closest('dialog')
    const observer = new MutationObserver(() => {
      const cancel = [...panel.querySelectorAll('button:enabled')].find(el => el.textContent === '取消任务')
      if (!cancel) return
      observer.disconnect()
      clearTimeout(timer)
      cancel.click()
      resolve()
    })
    const timer = setTimeout(() => {
      observer.disconnect()
      reject(new Error('No cancellable verification job appeared'))
    }, 30000)
    observer.observe(panel, { childList: true, subtree: true })
    start.click()
  }))
  await idle(modal)
  const alert = modal.getByRole('alert')
  if (!await alert.count()) return false
  assert.match(await alert.textContent(), /备份(?:任务|操作)已取消/)
  return true
}

async function verifyAgain(ctx, modal, bundle) {
  await entry(modal, bundle)
  await ctx.snap('backup-03-reopened')
  // The verifier can finish before a cancellation arrives. Check the actual
  // receipt in that case and retry once, keeping native cancellation mandatory.
  const attempts = []
  ctx.evidence.backup.verificationCancellation = attempts
  for (let i = 0; i < 2; i++) {
    const cancelled = await cancelVerification(modal)
    if (!cancelled) await completed(modal, '校验通过', bundle)
    await entry(modal, bundle, { verified: !cancelled })
    assert.equal(hash(await bytes(join(bundle, 'backup.json'))), ctx.evidence.backup.manifestSha256)
    attempts.push(cancelled ? 'cancelled' : 'completed')
    if (cancelled) break
  }
  assert.equal(attempts.at(-1), 'cancelled', 'Both verifications completed before cancellation. Native cancellation was not exercised')
  await ctx.snap('backup-04-cancelled')
  await button(modal, '校验').click()
  await completed(modal, '校验通过', bundle)
  await entry(modal, bundle)
  await ctx.folderDialog(button(modal, '校验已有备份目录'), verifyTitle, bundle)
  await completed(modal, '校验通过，已加入清单', bundle)
  await entry(modal, bundle)
  await unchanged(ctx, 'rechecked')
  await ctx.pass('The catalog survives restart. Native verification cancellation, retry and picker-based re-import preserve one verified record for the same bundle')
}

async function damagedCopy(from, to, prefix = '') {
  const parent = await identity(from, true)
  await mkdir(to)
  const target = await identity(to, true)
  for (const file of await readdir(from)) {
    const path = join(from, file)
    const relative = prefix + file
    const stat = await lstat(path)
    assert.ok(!stat.isSymbolicLink())
    if (stat.isDirectory()) {
      await damagedCopy(path, join(to, file), relative + '/')
    } else {
      const data = await bytes(path)
      if (relative === binaryName) data[0] ^= 1
      await create(join(to, file), data)
    }
    assert.equal(await identity(from, true), parent)
    assert.equal(await identity(to, true), target)
  }
}

async function rejectCorruption(ctx, modal, bundle) {
  await ctx.verifyFixture()
  const damaged = join(ctx.root, '校验失败样本')
  await damagedCopy(bundle, damaged)
  const change = join('project', binaryName)
  const actual = await bytes(join(damaged, change))
  const expected = await bytes(join(bundle, change))
  assert.notEqual(hash(actual), hash(expected))
  actual[0] ^= 1
  assert.ok(actual.equals(expected))
  await ctx.folderDialog(button(modal, '校验已有备份目录'), verifyTitle, damaged)
  const failure = modal.getByRole('alert').filter({ hasText: /备份内容|完整性|哈希/ })
  await failure.waitFor({ timeout: 90000 })
  await entry(modal, bundle)
  ctx.evidence.backup.corruptionError = await failure.textContent()
  await unchanged(ctx, 'damaged-copy-rejected')
  await ctx.snap('backup-05-damaged')
  await ctx.pass('A one-byte change in the disposable copy is rejected. The intact backup is still the sole verified catalog entry')
}

async function restore(ctx, modal, bundle) {
  const destination = ctx.exportsDir
  const ask = async path => {
    await ctx.folderDialog(button(modal, '还原到独立位置'), restoreTitle, path)
    const confirm = button(modal, '确认还原完整副本')
    await confirm.waitFor({ timeout: 90000 })
    const paths = await modal.locator('.backup-confirm dd').allTextContents()
    assert.deepEqual(paths.map(normal), [bundle, path].map(normal))
    return confirm
  }
  await ask(destination)
  const back = button(modal, '返回清单')
  await ctx.page.waitForFunction(() => document.activeElement?.textContent === '返回清单')
  await ctx.snap('backup-06-restore-confirm')
  await back.click()
  await idle(modal)
  assert.deepEqual(await readdir(destination), ['原有说明.txt'])
  await ctx.folderDialog(button(modal, '还原到独立位置'), restoreTitle, ctx.location)
  await modal.getByRole('alert').filter({ hasText: /原项目.*之外/ }).waitFor({ timeout: 90000 })
  assert.equal(await button(modal, '确认还原完整副本').count(), 0)
  await entry(modal, bundle)
  await unchanged(ctx, 'recursive-restore-rejected')
  const confirm = await ask(destination)
  await confirm.click()
  await modal.getByRole('status').filter({ hasText: '独立副本还原完成 · ' }).waitFor({ timeout: 90000 })
  const copy = await child(destination, 'vss-restore-', '原有说明.txt')
  const payload = join(copy, 'project')
  await completed(modal, '独立副本还原完成', payload)
  await entry(modal, bundle)
  const db = join(payload, 'data', 'project.sqlite3')
  const snapshot = join(bundle, 'project', 'data', 'project.sqlite3')
  const evidence = ctx.evidence.backup
  evidence.restored = basename(copy)
  assert.equal(hash(await bytes(join(copy, 'backup.json'))), evidence.manifestSha256)
  assert.equal(hash(await bytes(db)), evidence.snapshotSha256)
  assert.equal(hash(await bytes(join(payload, imageName))), evidence.pngSha256)
  const ids = await Promise.all([ctx.database, snapshot, db].map(path => identity(path, false)))
  assert.equal(new Set(ids).size, 3)
  await unchanged(ctx, 'restored')
  await ctx.snap('backup-07-restored')
  await closePanel(modal)
  await ctx.pass('The safe choice leaves the target untouched. A recursive restore is rejected and a fresh separate project matches the snapshot database and PNG hashes')
  return payload
}

async function verifyBinding(ctx, payload, source) {
  const open = ctx.page.getByRole('button', { name: /^打开项目/ })
  await ctx.folderDialog(open, '打开 vss 项目文件夹', payload)
  const blocked = ctx.page.getByRole('alert').filter({ hasText: '项目路径、文件夹或数据库已变更' })
  await blocked.waitFor()
  assert.equal(await ctx.draft().count(), 0)
  ctx.evidence.backup.bindingError = await blocked.textContent()
  await ctx.snap('backup-08-binding')
  await unchanged(ctx, 'foreign-file-identity-refused')
  await ctx.openProject()
  assert.equal(await ctx.draft().inputValue(), finalText)
  assert.deepEqual(await readDisk(ctx), source)
  await ctx.snap('backup-09-original')
  await ctx.closeWindow()
  await unchanged(ctx, 'original-reopened-and-closed')
  await ctx.pass('The restored project cannot silently replace the registered project. The original still opens with unchanged history, receipts, database and local binding')
}

export async function run(ctx) {
  const { exercise, mode } = ctx.evidence
  assert.match(exercise, uuid)
  assert.equal(mode, 'backup')
  assert.equal(basename(ctx.root), 'vss-writing-' + exercise)
  assert.equal(ctx.location, join(ctx.root, '中文测试 01'))
  assert.equal(ctx.database, join(ctx.location, 'data', 'project.sqlite3'))
  assert.equal(ctx.exportsDir, join(ctx.root, '副本'))
  await identity(ctx.root, true)
  const evidence = ctx.evidence.backup = { reads: [], complete: false }
  await start(ctx)
  const { modal, source } = await prepare(ctx)
  const bundle = await makeBackup(ctx, modal)
  await ctx.closeWindow()
  await unchanged(ctx, 'first-close')

  await start(ctx)
  await ctx.openProject()
  assert.equal(await ctx.draft().inputValue(), finalText)
  const reopened = await openPanel(ctx)
  await verifyAgain(ctx, reopened, bundle)
  await rejectCorruption(ctx, reopened, bundle)
  const payload = await restore(ctx, reopened, bundle)
  await ctx.closeWindow()
  await unchanged(ctx, 'second-close')

  await start(ctx)
  await verifyBinding(ctx, payload, source)
  assert.deepEqual(ctx.evidence.exits.map(exit => exit.code), [0, 0, 0])
  assert.deepEqual(ctx.evidence.errors, [])
  const helper = fileURLToPath(new URL('./verify-backup.py', import.meta.url))
  const { stdout } = await runFile('python', ['-X', 'utf8', '-I', '-B', helper, ctx.root],
    { windowsHide: true, timeout: 90000, maxBuffer: 1024 * 1024 })
  const report = JSON.parse(stdout)
  assert.equal(report.complete, true)
  assert.equal(report.exercise, exercise)
  const encoded = JSON.stringify(report, null, 2)
  await create(join(ctx.root, 'backup-evidence.json'), encoded)
  evidence.reportSha256 = hash(encoded)
  evidence.complete = true
  await ctx.pass('Independent read-only verification matched all SQLite tables, content, inventory, image bytes and empty directories after all three native exits')
}
