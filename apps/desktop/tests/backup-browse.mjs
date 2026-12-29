// P0-06-BACKUP-BROWSE. Full renderer, synthetic Tauri IPC, no Windows I/O.
import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer, preview } from 'vite'

const built = process.env.VSS_STUDIO_DIST === '1'
const evidence = process.env.VSS_BACKUP_EVIDENCE_DIR
const root = fileURLToPath(new URL('../', import.meta.url))
const base = { root, configFile: false, envDir: false, logLevel: 'error' }
const local = { host: '127.0.0.1', port: 0, cors: false, open: false }
const edge = 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'
const uuid = n => '11111111-2222-4333-8444-' + String(n).padStart(12, '0')
const project = { id: uuid(15001), title: '合成项目'.repeat(25), path: 'D:\\合成项目' }
const destination = 'G:\\保留原有文件\\还原副本'
const count = 10_000

function mock({ project, count, destination }) {
  const work = { id: crypto.randomUUID(), documentId: crypto.randomUUID(), title: '合成作品', revision: 1,
    updatedAt: 2, sectioned: false, chapters: [{ id: crypto.randomUUID(), title: '第一章', text: '保留原稿。', archived: false, updatedAt: 1 }] }
  const row = n => ({
    id: '11111111-2222-4333-8444-' + String(n).padStart(12, '0'), projectId: project.id,
    createdAt: 1700000000 + n, schema: [4, 27, 28][n % 3], files: 4, bytes: 1024 * (n + 1),
    path: n === 77 || n === 78 ? (n === 77 ? 'E:\\甲\\' + '长路径\\'.repeat(60) : 'F:\\乙\\') + '同名'
      : 'E:\\合成备份\\副本' + n,
    verification: n === 5 ? 'failed' : n === 6 ? 'unchecked' : 'verified',
    manifestSha256: n === 6 ? undefined : 'a'.repeat(64),
  })
  const catalog = { entries: Array.from({ length: count }, (_, i) => row(i + 1)),
    settings: { enabled: false, intervalMinutes: 30, folder: null }, lastError: null }
  const tokens = new Map()
  const calls = []
  const pending = {}
  const options = { path: destination }
  const problems = []
  window.fixture = { row, catalog, calls, options, pending, tokens, problems }
  window.__TAURI_INTERNALS__ = {
    transformCallback: () => 1,
    invoke: async (command, args) => {
      calls.push([command, args])
      if (command === 'plugin:event|listen') return 1
      if (command === 'mark_editor_ready') return
      if (command === 'undo_candidate') return null
      if (command === 'list_projects') return [project]
      if (command === 'open_recent') return { ...project, works: [work], drafts: [] }
      if (args.projectId && args.projectId !== project.id) problems.push('Wrong project')
      if (Object.hasOwn(args, 'path')) problems.push('Submitted path')
      if (options.pause?.includes(command)) await new Promise(resolve => { pending[command] = resolve })
      if (command === 'backup_state') {
        if (options.failState) throw Error('清单暂不可读。')
        return structuredClone(catalog)
      }
      if (command === 'backup_choose') {
        if (!options.path) return null
        const token = crypto.randomUUID()
        tokens.set(token, { path: options.path, purpose: args.purpose })
        return { token, path: options.path }
      }
      if (command === 'backup_release') {
        if (!tokens.delete(args.token)) problems.push('Unknown release')
        return
      }
      if (command === 'backup_cancel') return options.acceptCancel ?? true
      const folder = tokens.get(args.token)
      if (args.token && !folder) problems.push('Unheld token')
      if (args.token && options.expired) throw Error('目录授权已失效，请重新选择。')
      if (command === 'backup_configure') {
        if (folder && folder.purpose !== 'backup') problems.push('Wrong configuration token')
        const { enabled, intervalMinutes } = args
        return catalog.settings = { enabled, intervalMinutes, folder: folder?.path ?? catalog.settings.folder }
      }
      const entry = catalog.entries.find(item => item.id === args.backupId)
      if (command === 'backup_verify') {
        if (options.rejectVerify) throw Error(options.rejectVerify)
        entry.manifestSha256 = 'a'.repeat(64)
        entry.verification = 'verified'
        return { ...entry, ...options.verifyReceipt }
      }
      if (command === 'backup_restore') {
        if (folder.purpose !== 'restore') problems.push('Wrong restore token')
        if (options.rejectRestore) throw Error(options.rejectRestore)
        const path = folder.path + '\\vss-restore-' + crypto.randomUUID() + '\\project'
        return { ...entry, path, ...options.restoreReceipt }
      }
      if (command === 'backup_create' || command === 'backup_import') {
        const create = command === 'backup_create'
        if (folder.purpose !== (create ? 'backup' : 'verify')) problems.push('Wrong job token')
        const entry = row(create ? 12001 : 12002)
        entry.path = folder.path + (create ? '\\vss-backup-' + entry.id : '')
        catalog.entries.push(entry)
        return structuredClone(entry)
      }
      problems.push(command)
      throw Error('Unexpected command ' + command)
    },
  }
}

if (built) assert.ok(existsSync(join(root, 'dist/index.html')), 'Run pnpm build first')
const server = built ? await preview({ ...base, preview: local })
  : await createServer({ ...base, server: { ...local, hmr: false, watch: null } })
let browser
try {
  if (!built) await server.listen()
  browser = await chromium.launch({ headless: true, executablePath: process.env.VSS_EDGE_PATH || process.env.CHROMIUM_PATH || (existsSync(edge) ? edge : undefined) })
  const page = await browser.newPage({ viewport: { width: 750, height: 510 } })
  page.setDefaultTimeout(10000)
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.addInitScript(mock, { project, count, destination })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await page.locator('.recent').click()
  const modal = page.getByRole('dialog', { name: '项目备份与恢复' })
  const button = name => modal.getByRole('button', { name, exact: true })
  const click = name => button(name).click()
  const snap = async name => { if (evidence) await page.screenshot({ path: join(evidence, name + '.png') }) }
  const idle = () => button('刷新').and(modal.locator(':enabled')).waitFor()
  const alert = text => modal.getByRole('alert').filter({ hasText: text }).waitFor()
  const status = text => modal.getByRole('status').filter({ hasText: text }).waitFor()
  const search = modal.getByRole('searchbox')
  const details = modal.getByRole('region', { name: '备份详情' })
  const selected = modal.getByRole('option', { selected: true }).and(modal.locator('.backup-row'))
  const identity = () => selected.getAttribute('data-backup-id')
  const calls = command => page.evaluate(command => window.fixture.calls.filter(([name]) => name === command), command)
  const configure = options => page.evaluate(options => Object.assign(window.fixture.options, options), options)
  const tokens = () => page.evaluate(() => window.fixture.tokens.size)
  const choose = n => search.fill(uuid(n))
  const focused = target => target.evaluate(element => document.activeElement === element)
  const restore = '还原到独立位置'
  const confirm = '确认还原完整副本'
  const geometry = async (...targets) => {
    for (const target of targets) assert.ok(await target.evaluate(element => {
      const rect = element.getBoundingClientRect()
      return rect.top >= 0 && rect.bottom <= innerHeight && rect.left >= 0 && rect.right <= innerWidth &&
        element.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2))
    }), 'Control outside viewport or covered: ' + await target.textContent())
    assert.ok(await modal.evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))
  }
  await page.getByTestId('open-backup').click()
  await idle()
  assert.equal(await modal.getByRole('button', { name: /刷新/ }).count(), 1)
  assert.equal(await modal.locator('.backup-entries li').count(), 50)
  assert.equal(await identity(), uuid(count))
  await geometry(search, button('刷新'), button('立即备份'), button(restore), button('校验'), button('下一页'))
  await snap('01-list')
  const reads = (await calls('backup_state')).length
  await click('下一页')
  assert.equal(await identity(), uuid(count - 50))
  assert.ok(await focused(selected))
  await page.keyboard.press('ArrowUp')
  assert.equal(await identity(), uuid(count - 49))
  await page.keyboard.press('End')
  assert.equal(await identity(), uuid(1))
  await page.keyboard.press('Home')
  assert.equal(await identity(), uuid(count))
  await page.keyboard.press('Control+f')
  assert.ok(await focused(search))
  await search.fill('同名')
  assert.equal(await modal.locator('.backup-row').count(), 2)
  await modal.getByLabel('排序方式').selectOption('smallest')
  assert.equal(await identity(), uuid(77))
  await modal.locator('.backup-row').last().click()
  await modal.getByLabel('排序方式').selectOption('largest')
  assert.equal(await identity(), uuid(78))
  await modal.getByLabel('备份版本').selectOption('28')
  assert.equal(await identity(), uuid(77))
  const sourcePath = await details.locator('.backup-path').textContent()
  assert.ok(sourcePath.startsWith('E:\\甲\\') && sourcePath.endsWith('\\同名') && sourcePath.length > 240)
  await geometry(button(restore), button('校验'), button('重置'))
  await snap('02-long-path')
  await modal.getByLabel('校验状态').selectOption('failed')
  await modal.getByText(/没有符合条件/).waitFor()
  assert.equal(await button(restore).count(), 0)
  await click('重置')
  assert.equal((await calls('backup_state')).length, reads)

  // Make deletion/selection races deterministic, and leave room in the catalog.
  await page.evaluate(() => { window.fixture.catalog.entries.length = 200 })
  await click('刷新')
  await idle()
  assert.equal(await selected.count(), 0)
  assert.equal(await button(restore).count(), 0)
  await modal.locator('.backup-row').first().click()
  assert.equal(await identity(), uuid(200))
  await page.evaluate(() => window.fixture.catalog.entries.unshift(window.fixture.row(201)))
  await click('刷新')
  await idle()
  assert.equal(await identity(), uuid(200))

  // Preserve unsaved schedules and authorizations across refresh. A rejected
  // token cannot silently fall back to a previously configured directory.
  const settings = modal.getByRole('button', { name: /^自动备份/ })
  const minutes = modal.getByRole('spinbutton')
  await settings.click()
  await modal.getByRole('checkbox').check()
  await minutes.fill('4')
  assert.ok(await button('保存设置').isDisabled())
  await minutes.fill('15')
  await configure({ path: 'H:\\首次选择' })
  await click('选择备份目录')
  await configure({ path: 'H:\\定时备份' })
  await click('选择备份目录')
  await click('返回清单')
  assert.ok(await focused(settings))
  assert.equal(await tokens(), 1)
  await click('刷新')
  await idle()
  await settings.click()
  assert.equal(await minutes.inputValue(), '15')
  assert.ok(await modal.getByRole('checkbox').isChecked())
  await geometry(button('保存设置'), button('返回清单'), minutes)
  await click('保存设置')
  await status('自动备份设置已保存')
  assert.equal(await tokens(), 0)
  assert.deepEqual(await page.evaluate(() => window.fixture.catalog.settings),
    { enabled: true, intervalMinutes: 15, folder: 'H:\\定时备份' })
  await configure({ path: 'H:\\失效', expired: true })
  await click('选择备份目录')
  await click('保存设置')
  await alert('目录授权已失效')
  assert.equal(await tokens(), 0)
  assert.ok(await button('保存设置').isDisabled())
  await click('放弃更改')
  await click('返回清单')

  await configure({ path: null, expired: false })
  await click('立即备份')
  await status('已取消选择目录')
  assert.equal((await calls('backup_create')).length, 0)
  for (const n of [5, 6]) {
    await choose(n)
    assert.ok(await button(restore).isDisabled())
    await click('校验')
    await status('校验通过 · ')
    await idle()
    assert.equal(await identity(), uuid(n))
    assert.ok(await button(restore).isEnabled())
  }
  await choose(77)
  await configure({ path: 'E:\\合成备份' })
  await click('立即备份')
  await status('备份完成 · ')
  assert.equal(await identity(), uuid(12001))
  await configure({ path: 'F:\\存档\\待校验' })
  await click('校验已有备份目录')
  await status('校验通过，已加入清单 · ')
  assert.equal(await identity(), uuid(12002))
  assert.equal(await tokens(), 0)

  // Native verdicts and current catalog must agree before reporting success.
  await choose(77)
  await configure({ failState: true })
  await click('校验')
  await alert('清单暂不可读')
  assert.doesNotMatch(await modal.getByRole('status', { includeHidden: true }).textContent(), /校验通过/)
  assert.ok(await button(restore).isDisabled())
  assert.ok(await button('校验').isDisabled())
  await configure({ failState: false })
  await click('刷新')
  await idle()
  assert.ok(await button(restore).isDisabled())
  await configure({ verifyReceipt: { path: 'D:\\同名' } })
  await click('校验')
  await alert('无法核对操作回执')
  assert.ok(await button(restore).isDisabled())
  await configure({ verifyReceipt: null })
  await click('校验')
  await status('校验通过 · ')
  const verified = (await calls('backup_verify')).length
  for (const path of [project.path, project.path + '\\内部', sourcePath, 'E:\\合成备份\\副本5']) {
    await configure({ path })
    await click(restore)
    await alert('原项目及已有备份之外')
    assert.equal(await tokens(), 0)
    assert.equal(await button(confirm).count(), 0)
  }
  assert.equal((await calls('backup_verify')).length, verified)
  await configure({ path: destination, rejectVerify: '备份校验失败。' })
  await click(restore)
  await alert('备份校验失败')
  assert.equal(await tokens(), 0)
  assert.ok(await button(restore).isDisabled())
  assert.equal((await calls('backup_restore')).length, 0)
  await configure({ rejectVerify: null })
  await click('校验')
  await status('校验通过 · ')

  const resume = command => page.evaluate(command => {
    window.fixture.pending[command]()
    delete window.fixture.pending[command]
  }, command)
  const twice = button => button.evaluate(element => { element.click(); element.click() })
  await configure({ pause: ['backup_verify', 'backup_cancel'] })
  await twice(button(restore))
  await button('取消任务').waitFor()
  assert.equal(await tokens(), 1)
  await twice(button('取消任务'))
  await status('正在请求取消')
  assert.ok(await button('刷新').isDisabled())
  await page.keyboard.press('Escape')
  assert.ok(await modal.isVisible())
  assert.equal((await calls('backup_cancel')).length, 1)
  await resume('backup_verify')
  await idle()
  await status('已停止还原流程')
  assert.equal(await button(confirm).count(), 0)
  assert.equal(await tokens(), 0)
  await resume('backup_cancel')
  await status('已停止还原流程')

  // An interrupted check may leave an old verified record in the native
  // catalog. Only a new successful verification can re-enable restore.
  const cancelRecheck = async (accepted, rejectVerify) => {
    await configure({ pause: ['backup_verify'], acceptCancel: accepted, rejectVerify })
    await click('校验')
    await click('取消任务')
    await status(accepted ? '已请求取消' : '任务即将结束')
    const check = (await calls('backup_verify')).at(-1)[1]
    assert.equal(check.backupId, uuid(77))
    assert.ok(check.jobId)
    assert.equal((await calls('backup_cancel')).at(-1)[1].jobId, check.jobId)
    const before = (await calls('backup_state')).length
    await resume('backup_verify')
    await idle()
    assert.ok((await calls('backup_state')).length > before)
    assert.equal(await identity(), uuid(77))
  }
  await cancelRecheck(true, '备份任务已取消。')
  await alert('备份任务已取消')
  assert.ok((await modal.getByRole('alert').textContent()).includes(sourcePath))
  assert.equal(await page.evaluate(id => window.fixture.catalog.entries.find(row => row.id === id).verification, uuid(77)), 'verified')
  assert.equal(await selected.locator('.backup-verification').textContent(), '尚未校验')
  assert.ok(await button(restore).isDisabled())
  await click('刷新')
  await idle()
  assert.equal(await identity(), uuid(77))
  assert.ok(await button(restore).isDisabled())
  assert.ok(await button('校验').isEnabled())

  // A late cancellation cannot override the completed check and fresh catalog.
  await cancelRecheck(false, null)
  await status('校验通过 · ' + sourcePath)
  assert.equal(await modal.getByRole('alert').count(), 0)
  assert.equal(await selected.locator('.backup-verification').textContent(), '校验通过')
  assert.ok(await button(restore).isEnabled())
  assert.equal((await calls('backup_restore')).length, 0)
  await configure({ pause: [], acceptCancel: true })
  const ask = async () => {
    await click(restore)
    await button(confirm).waitFor()
    assert.equal(await tokens(), 1)
    assert.ok(await focused(button('返回清单')))
    assert.deepEqual(await modal.locator('.backup-confirm dd').allTextContents(), [sourcePath, destination])
  }
  await ask()
  await geometry(button(confirm), button('返回清单'))
  await button(confirm).dispatchEvent('keydown', { key: 'Enter', code: 'Enter', isComposing: true, cancelable: true })
  assert.equal((await calls('backup_restore')).length, 0)
  await snap('03-confirm')
  await page.keyboard.press('Escape')
  await idle()
  await status('已取消还原')
  assert.ok(await focused(selected))
  assert.equal(await tokens(), 0)
  assert.equal((await calls('backup_restore')).length, 0)
  await ask()
  await page.evaluate(() => { window.fixture.catalog.entries.find(row => row.path.endsWith('同名')).verification = 'failed' })
  await click(confirm)
  await alert('校验未通过')
  assert.equal((await calls('backup_restore')).length, 0)
  assert.equal(await tokens(), 0)
  await click('校验')
  await status('校验通过 · ')
  await ask()
  await configure({ expired: true })
  await click(confirm)
  await alert('目录授权已失效')
  assert.ok((await modal.getByRole('alert').textContent()).includes(destination))
  assert.equal(await tokens(), 0)
  await configure({ expired: false, restoreReceipt: { path: project.path } })
  await ask()
  await click(confirm)
  await alert('无法核对操作回执')
  assert.doesNotMatch(await modal.getByRole('status', { includeHidden: true }).textContent(), /还原完成/)
  assert.equal(await tokens(), 0)
  await configure({ restoreReceipt: null, pause: ['backup_restore'] })
  await ask()
  await configure({ rejectRestore: '还原任务已取消，已创建的文件原样保留。' })
  await click(confirm)
  await click('取消任务')
  await status('已请求取消')
  await resume('backup_restore')
  await alert('还原任务已取消')
  assert.ok((await modal.getByRole('alert').textContent()).includes(destination))
  assert.equal(await tokens(), 0)
  await configure({ rejectRestore: null })
  await ask()
  const beforeRestore = (await calls('backup_restore')).length
  await twice(button(confirm))
  await button('取消任务').waitFor()
  assert.equal((await calls('backup_restore')).length, beforeRestore + 1)
  assert.ok(await button(restore).isDisabled())
  assert.equal(await tokens(), 1)
  await resume('backup_restore')
  await status('独立副本还原完成')
  const result = await modal.getByRole('status').textContent()
  assert.ok(result.startsWith('独立副本还原完成 · ' + destination + '\\vss-restore-') && result.endsWith('\\project'))
  assert.equal(await tokens(), 0)
  await snap('04-restored')
  await click('刷新')
  await idle()
  assert.equal(await identity(), uuid(77))
  assert.ok((await modal.locator('.backup-last-copy').textContent()).endsWith(result.split(' · ')[1]))
  await geometry(button(restore), button('校验'))
  await settings.click()
  await click('选择备份目录')
  await click('返回清单')
  assert.equal(await tokens(), 1)
  await click('关闭')
  await modal.waitFor({ state: 'hidden' })
  assert.equal(await tokens(), 0)
  assert.equal((await calls('backup_choose')).length, (await calls('backup_release')).length + 1)
  await page.getByTestId('open-backup').click()
  await idle()
  assert.equal(await modal.locator('.backup-last-copy').count(), 0)
  await page.setViewportSize({ width: 1152, height: 760 })
  await geometry(button(restore), search, button('校验'))
  await snap('05-desktop')
  await click('关闭')
  assert.deepEqual(errors, [])
  assert.deepEqual(await page.evaluate(() => window.fixture.problems), [])
  console.log('Backup browser · synthetic IPC', browser.version(), built ? '(dist)' : '(source)', count, 'rows')
} finally {
  await browser?.close()
  await server.close()
}
