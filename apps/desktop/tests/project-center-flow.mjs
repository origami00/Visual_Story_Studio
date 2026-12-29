// P0-06-PROJECT-CENTER · run from apps/desktop. Never open an actual project.
import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer, preview } from 'vite'

const evidence = process.env.VSS_CENTER_EVIDENCE_DIR
const edge = 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'
const projectId = n => '11111111-2222-4333-8444-' + String(n).padStart(12, '0')
const projectCount = process.env.VSS_LARGE_PROJECT_SCALE === 'extended' ? 2048 : 28
const projects = Array.from({ length: projectCount }, (_, i) => ({
  id: projectId(i),
  title: i < 2 ? '渡口手记' : i === 26 ? 'ＡＢＣ · 远山' : '北方档案 ' + i,
  path: 'F:\\Synthetic\\分区' + i + '\\草稿\\' + '北方工作室'.repeat(i === 26 ? 20 : 1),
}))

const built = process.env.VSS_STUDIO_DIST === '1'
const root = fileURLToPath(new URL('../', import.meta.url))
const base = { root, configFile: false, envDir: false, logLevel: 'error' }
const local = { host: '127.0.0.1', port: 0, cors: false, open: false }
if (built) assert.ok(existsSync(join(root, 'dist/index.html')), 'VSS_STUDIO_DIST=1 requires pnpm build')
const server = built ? await preview({ ...base, preview: local })
  : await createServer({ ...base, server: { ...local, hmr: false, watch: null } })
let browser
try {
  if (!built) await server.listen()
  browser = await chromium.launch({ headless: true, executablePath: process.env.VSS_EDGE_PATH || process.env.CHROMIUM_PATH || (existsSync(edge) ? edge : undefined) })
  const page = await browser.newPage({ viewport: { width: 1152, height: 760 } })
  page.setDefaultTimeout(10000)
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.addInitScript(projects => {
    window.calls = []
    window.openMode = 'fail'
    window.upgradeOptions = { from: 4 }
    let pendingUpgrade
    const work = { id: '44444444-2222-4333-8444-000000000001', documentId: '44444444-2222-4333-8444-000000000002',
      title: '归档合成稿', revision: 1, updatedAt: 2, sectioned: false,
      chapters: [{ id: '44444444-2222-4333-8444-000000000003', title: '第一章', text: '保留的原稿。', archived: false, updatedAt: 1 }] }
    let summary = { id: work.id, documentId: work.documentId, title: work.title, description: '校验说明',
      workType: 'novel', archived: true, archivedAt: 2, updatedAt: 2, chapterCount: 1, characterCount: 6 }
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (command, args) => {
        window.calls.push([command, args])
        if (command === 'plugin:event|listen') return 1
        if (command === 'mark_editor_ready' || command === 'close_project') return
        if (command === 'cancel_upgrade') {
          if (window.holdCancellation) {
            await new Promise(resolve => { window.releaseCancellation = resolve })
            window.holdCancellation = false
          }
          if (pendingUpgrade?.token === args.token) pendingUpgrade = undefined
          if (window.rejectCancellation) {
            window.rejectCancellation = false
            throw Error('未收到取消升级的确认。')
          }
          return
        }
        if (command === 'list_projects') return projects.slice(0, 20)
        if (command === 'list_registered_projects') return { projects, invalidCount: 1 }
        if (command === 'list_works') return [summary]
        if (command === 'undo_candidate') return null
        if (command === 'set_work_archived') {
          if (args.expectedUpdatedAt !== summary.updatedAt || args.workId !== work.id)
            throw Error('Unexpected work mutation')
          summary = { ...summary, archived: args.archived, archivedAt: args.archived ? 3 : null, updatedAt: 3 }
          return summary
        }
        if (command === 'refresh_project') {
          const next = { ...projects.find(item => item.id === args.projectId), works: summary.archived ? [] : [work], drafts: [] }
          return new Promise(resolve => { window.finishRefresh = () => resolve(next) })
        }
        if (command === 'diagnose_project') {
          return new Promise(resolve => { window.respond = report => resolve({ ...report, projectId: args.projectId }) })
        }
        if (command === 'open_project') throw 'VSS_UPGRADE_REQUIRED:' + projects[1].id + ':27'
        if (command === 'open_recent') {
          if (window.openMode === 'fail') throw Error('原目录不可访问。')
          if (window.openMode === 'upgrade') {
            const { from, wire = String(from), requestedId = args.id } = window.upgradeOptions
            throw 'VSS_UPGRADE_REQUIRED:' + requestedId + ':' + wire
          }
          return { ...projects.find(item => item.id === args.id), works: [], drafts: [] }
        }
        if (command === 'prepare_upgrade') {
          const { title, path } = projects.find(item => item.id === args.projectId)
          const { from, to = 28, echo = {} } = window.upgradeOptions
          if (from > 28) throw Error('项目数据库版本高于此程序支持的版本。')
          pendingUpgrade = { token: crypto.randomUUID(), projectId: args.projectId, title, path, from, to, bytes: 8192 }
          return { ...pendingUpgrade, ...echo }
        }
        if (command === 'apply_upgrade') {
          if (pendingUpgrade?.token !== args.token) throw Error('确认已过期。')
          const { projectId, from, to } = pendingUpgrade
          const { outcome } = window.upgradeOptions
          pendingUpgrade = undefined
          if (outcome === 'partial') {
            window.upgradeOptions = { from: 27 }
            const path = 'F:\\Synthetic' + '\\长路径测试'.repeat(85) + '\\backups\\pre-migration\\backup-001\\database.sqlite'
            throw Error('升级中断。最后确认的数据库版本为 027。请保留项目及 026 版迁移前备份 ' + path + '。')
          }
          window.openMode = 'success'
          const project = projects.find(item => item.id === projectId)
          return {
            project: { ...project, id: outcome === 'bad-receipt' ? projects[0].id : projectId, works: [], drafts: [] },
            from, to, backupPath: 'Synthetic/pre-migration/database.sqlite',
          }
        }
        throw Error('Unexpected ' + command)
      },
    }
  }, projects)
  const snap = async name => {
    if (evidence) await page.screenshot({ path: join(evidence, name + '.png') })
  }
  const btn = name => page.getByRole('button', { name, exact: true })
  const center = page.getByRole('dialog', { name: '本机项目中心' })
  const search = center.getByRole('searchbox')
  const pick = n => center.locator('[data-project-id="' + projectId(n) + '"]')
  const visible = n => pick(n).waitFor()
  const open = async () => { await btn('本机项目中心').click(); await center.waitFor() }
  const scans = () => page.evaluate(() => window.calls.filter(([cmd]) => cmd === 'diagnose_project'))
  const registryReads = () => page.evaluate(() => window.calls.filter(([cmd]) => cmd === 'list_registered_projects').length)
  const respond = report => page.evaluate(report => window.respond(report), report)
  const good = { status: 'ok', schemaVersion: 6, fileCount: 18, databaseBytes: 1048576, totalBytes: 4194304,
    skippedCount: 0, truncated: false, message: '开发项目校验通过。' }
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await page.waitForFunction(() => document.title === 'Visual Story Studio')
  assert.doesNotMatch(await page.locator('body').innerText(), /开发版|开发项目|仅供试用|Development/u)
  await page.getByText('正文保存在所选文件夹', { exact: false }).waitFor()
  await open()
  await visible(0)
  assert.deepEqual(await page.evaluate(() => window.calls.filter(([cmd]) =>
    ['list_registered_projects', 'diagnose_project', 'open_recent'].includes(cmd))), [['list_registered_projects', {}]])
  await search.fill('abc 分区26')
  await visible(26)
  assert.equal(await center.locator('[data-project-id]').count(), 1)
  await btn('固定项目').click()
  await btn('取消固定').waitFor()
  await btn('隐藏项目').click()
  await pick(26).waitFor({ state: 'detached' })
  await btn('已隐藏').click()
  await visible(26)
  await btn('恢复显示').click()
  await btn('已固定').click()
  await visible(26)
  await center.getByRole('button', { name: '打开项目', exact: true }).click()
  await center.getByRole('alert').filter({ hasText: '原目录不可访问。' }).waitFor()
  assert.deepEqual(await page.evaluate(() => window.calls.find(([cmd]) => cmd === 'open_recent')),
    ['open_recent', { id: projectId(26) }])
  const upgrade = page.getByRole('dialog', { name: '升级项目' })
  const approve = upgrade.getByRole('button', { name: '备份并升级' })
  const openSelected = center.getByRole('button', { name: '打开项目', exact: true })
  const hasFocus = locator => locator.evaluate(element => document.activeElement === element)
  const upgradeCalls = () => page.evaluate(() => window.calls.filter(([cmd]) =>
    ['prepare_upgrade', 'apply_upgrade', 'cancel_upgrade'].includes(cmd)))
  async function offer(options, id = 26) {
    await page.evaluate(options => {
      if (options) window.upgradeOptions = options
      window.openMode = 'upgrade'
    }, options)
    await pick(id).click()
    await openSelected.click()
  }
  async function review(from) {
    await upgrade.getByText(`项目格式需要从 ${String(from).padStart(3, '0')} 升级到 028`, { exact: false }).waitFor()
    await upgrade.getByText('升级后旧版无法打开此项目。', { exact: false }).waitFor()
    await upgrade.getByText('backups/pre-migration', { exact: false }).waitFor()
    assert.equal(await approve.isDisabled(), true)
    assert.equal(await hasFocus(upgrade.getByRole('checkbox')), true)
  }
  await search.fill('abc 分区26')
  for (const from of [4, 5, 6, 27]) {
    await offer({ from })
    await review(from)
    if (from === 6) {
      await upgrade.getByRole('checkbox').check()
      await page.evaluate(() => { window.holdCancellation = true })
    }
    if (from === 4) await page.keyboard.press('Escape')
    else await upgrade.getByRole('button', { name: '暂不升级' }).click()
    if (from === 6) {
      // Wait for the cancellation request, then attempt to dismiss again.
      // No approved token or project selector can be used while it is pending.
      await page.waitForFunction(() => !!window.releaseCancellation)
      assert.ok(await upgrade.isVisible(), 'a pending native cancellation must keep the review guarded')
      assert.ok(await approve.isDisabled())
      assert.ok(await page.locator('dialog.pc button.primary').isDisabled())
      await page.keyboard.press('Escape')
      assert.ok(await upgrade.isVisible())
      await page.evaluate(() => window.releaseCancellation())
    }
    await upgrade.waitFor({ state: 'hidden' })
    await visible(26)
    assert.equal(await search.inputValue(), 'abc 分区26')
    assert.equal(await btn('已固定').getAttribute('aria-pressed'), 'true')
    assert.equal(await pick(26).getAttribute('aria-selected'), 'true')
    assert.equal(await hasFocus(openSelected), true)
    assert.equal(await center.getByRole('alert').count(), 0, 'Cancelling should not revive unrelated open errors')
  }
  const cancelled = await upgradeCalls()
  assert.deepEqual(cancelled.map(([command]) => command), Array.from({ length: 4 }, () =>
    ['prepare_upgrade', 'cancel_upgrade']).flat())
  assert.ok(cancelled.filter(([command]) => command === 'prepare_upgrade').every(([, args]) =>
    args.projectId === projectId(26)))
  assert.equal(new Set(cancelled.filter(([command]) => command === 'cancel_upgrade').map(([, args]) => args.token)).size, 4)

  await offer({ from: 4, wire: '04' })
  await center.getByRole('alert').filter({ hasText: '无法连接到桌面服务' }).waitFor()
  assert.deepEqual(await upgradeCalls(), cancelled)
  await offer({ from: 27, requestedId: projectId(25) })
  await center.getByRole('alert').filter({ hasText: '升级信息与选中的项目或版本不符' }).waitFor()
  assert.deepEqual(await upgradeCalls(), cancelled, 'A different project ID must not request a plan')
  for (const options of [
    { from: 27, echo: { from: 26 } },
    { from: 27, echo: { projectId: projectId(25) } },
    { from: 27, echo: { path: projects[25].path } },
    { from: 27, echo: { title: '登记已更名' } },
    { from: 27, to: 27 },
  ]) {
    const before = (await upgradeCalls()).length
    await offer(options)
    await center.getByRole('alert').filter({ hasText: '升级信息与选中的项目或版本不符' }).waitFor()
    assert.equal(await upgrade.count(), 0)
    assert.deepEqual((await upgradeCalls()).slice(before).map(([command]) => command), ['prepare_upgrade', 'cancel_upgrade'])
  }
  await offer({ from: 29 })
  await center.getByRole('alert').filter({ hasText: '高于此程序支持的版本' }).waitFor()
  assert.equal(await upgrade.count(), 0)
  assert.equal((await upgradeCalls()).some(([command]) => command === 'apply_upgrade'), false)

  await btn('全部项目').click()
  await offer({ from: 27, outcome: 'bad-receipt' }, 25)
  await review(27)
  await upgrade.getByRole('checkbox').check()
  await approve.click()
  await center.getByRole('alert').filter({ hasText: '升级可能已提交' }).waitFor()
  assert.equal(await approve.count(), 0)
  await btn('最近打开').click()
  assert.equal(await center.locator('[data-project-id]').count(), 0)

  // Two identical project names. The second one must remain selected across
  // interruption, even though it isn't the first entry in the filtered list.
  await btn('全部项目').click()
  await search.fill('渡口')
  await pick(1).click()
  await page.setViewportSize({ width: 750, height: 510 })
  await btn('诊断项目').click()
  await respond({ ...good, schemaVersion: 26 })
  await center.getByText('026', { exact: true }).waitFor()
  await offer({ from: 26, outcome: 'partial' }, 1)
  await review(26)
  await upgrade.getByRole('checkbox').check()
  await approve.click()
  const interrupted = center.getByRole('alert').filter({ hasText: '最后确认的数据库版本为 027' })
  await interrupted.waitFor()
  assert.equal(await approve.count(), 0)
  assert.equal(await hasFocus(interrupted), true)
  assert.equal(await search.inputValue(), '渡口')
  assert.equal(await pick(1).getAttribute('aria-selected'), 'true')
  assert.equal(await center.getByRole('region', { name: '诊断报告' }).count(), 0)
  const recovery = await interrupted.innerText()
  assert.match(recovery, /渡口手记.*database\.sqlite/u)
  await snap('02-interrupted')
  // Keyboard users must be able to reach both ends of a long backup path
  // without moving to a different project or tabbing out of the warning.
  const atEdge = edge => page.waitForFunction(edge => {
    const message = document.activeElement
    const region = message?.closest('.pc-status')
    if (!region || region.scrollHeight <= region.clientHeight) return false
    return edge === 'start' ? region.scrollTop === 0 :
      region.scrollTop + region.clientHeight >= region.scrollHeight - 2
  }, edge)
  assert.equal(await interrupted.evaluate(element => getComputedStyle(element).userSelect), 'text')
  await atEdge('start')
  await page.keyboard.press('End')
  await atEdge('end')
  await page.keyboard.press('Home')
  await atEdge('start')
  assert.equal(await hasFocus(interrupted), true)
  await openSelected.click()
  await review(27)
  await upgrade.getByRole('checkbox').check()
  await upgrade.getByRole('button', { name: '暂不升级' }).click()
  await upgrade.waitFor({ state: 'hidden' })
  assert.equal(await hasFocus(openSelected), true)
  assert.equal(await interrupted.innerText(), recovery, 'The prior backup must still be locatable after a cancelled retry')
  await openSelected.click()
  await review(27)
  await page.evaluate(() => { window.rejectCancellation = true })
  await upgrade.getByRole('button', { name: '暂不升级' }).click()
  const cancellation = center.getByRole('alert').filter({ hasText: '未收到取消升级的确认' })
  await cancellation.waitFor()
  assert.equal(await hasFocus(cancellation), true)
  await atEdge('start')
  assert.equal(await interrupted.count(), 1, 'a cancellation error must not replace the upgrade backup path')
  assert.equal(await interrupted.innerText(), recovery)
  await pick(0).click()
  assert.equal(await interrupted.count(), 0)
  assert.equal(await cancellation.count(), 0)
  await page.evaluate(() => { window.openMode = 'fail' })
  await openSelected.click()
  const unavailable = center.getByRole('alert').filter({ hasText: '原目录不可访问。' })
  await unavailable.waitFor()
  assert.equal(await interrupted.count(), 0)
  await pick(1).click()
  await interrupted.waitFor()
  assert.equal(await interrupted.innerText(), recovery)
  assert.equal(await cancellation.count(), 0)
  assert.equal(await unavailable.count(), 0)
  await page.evaluate(() => { window.openMode = 'upgrade' })
  await page.setViewportSize({ width: 1152, height: 760 })
  await openSelected.click()
  await review(27)
  assert.deepEqual((await upgradeCalls()).at(-1), ['prepare_upgrade', { projectId: projectId(1) }])
  await upgrade.getByText(projects[1].path, { exact: true }).waitFor()
  await upgrade.getByRole('checkbox').check()
  await approve.click()
  await center.waitFor({ state: 'hidden' })
  const applied = (await upgradeCalls()).filter(([command]) => command === 'apply_upgrade')
  assert.equal(applied.length, 3)
  assert.equal(new Set(applied.map(([, args]) => args.token)).size, 3)
  await page.getByRole('heading', { name: projects[1].title }).waitFor()
  await btn('已归档').click()
  await btn('恢复').click()
  const restore = page.getByRole('dialog', { name: '恢复作品' })
  await restore.getByRole('button', { name: '恢复作品', exact: true }).click()
  await page.waitForFunction(() => typeof window.finishRefresh === 'function')
  assert.ok(await restore.isVisible(), 'The restoration dialog holds the workspace until the refreshed project arrives')
  await page.evaluate(() => window.finishRefresh())
  await restore.waitFor({ state: 'hidden' })
  await btn('活跃作品').click()
  await btn('打开').click()
  assert.equal(await page.getByRole('textbox', { name: '正文' }).inputValue(), '保留的原稿。')
  assert.equal(await page.evaluate(() => window.calls.filter(([command]) => command === 'set_work_archived').length), 1)
  await btn('项目库').click()
  await btn('本机项目中心').waitFor()
  assert.equal(await center.count(), 0)
  await open()
  await btn('最近打开').click()
  await visible(1)
  assert.equal(await center.getByRole('alert').count(), 0, 'A new center session must not remember the previous warning')
  const previousScans = [['diagnose_project', { projectId: projectId(1) }]]
  assert.deepEqual(await scans(), previousScans)
  assert.doesNotMatch(await page.evaluate(() => localStorage.getItem('vss.writer.project-center.v1')), /Synthetic|远山|草稿/)
  await btn('全部项目').click()
  await search.fill('渡口')
  await pick(1).click()
  await btn('诊断项目').click()
  assert.deepEqual(await scans(), [...previousScans, ...previousScans])
  await pick(0).click()
  await respond(good)
  await btn('诊断项目').waitFor()
  assert.ok(!(await center.getByText(good.message).isVisible()))
  await pick(1).click()
  await center.getByText(good.message).waitFor()
  await snap('01-verified')
  const beforeReopen = await registryReads()
  const reopenMs = []
  for (let index = 0; index < 5; index++) {
    await page.keyboard.press('Escape')
    await center.waitFor({ state: 'hidden' })
    const start = performance.now()
    await open()
    await visible(26)
    reopenMs.push(Number((performance.now() - start).toFixed(2)))
    assert.equal(await registryReads(), beforeReopen + index + 1)
    assert.equal(await center.locator('[data-project-id]').count(), Math.min(projectCount, 50))
  }
  assert.deepEqual(await scans(), [...previousScans, ...previousScans])
  await page.keyboard.press('Escape')
  await center.waitFor({ state: 'hidden' })
  // The library also binds the visible item. A native folder choice has no
  // cached list item and can confirm a newly verified registration.
  await page.evaluate(path => {
    window.openMode = 'upgrade'
    window.upgradeOptions = { from: 27, echo: { path } }
  }, projects[0].path)
  const beforeLibrary = (await upgradeCalls()).length
  await page.getByTitle(projects[1].path, { exact: true }).click()
  await page.getByRole('alert').filter({ hasText: '升级信息与选中的项目或版本不符' }).waitFor()
  assert.equal(await upgrade.count(), 0)
  assert.deepEqual((await upgradeCalls()).slice(beforeLibrary).map(([command]) => command), ['prepare_upgrade', 'cancel_upgrade'])
  await page.evaluate(() => { window.upgradeOptions = { from: 27, echo: { title: '新登记的合成项目' } } })
  await page.keyboard.press('Control+o')
  await review(27)
  await upgrade.getByText('新登记的合成项目', { exact: false }).waitFor()
  await upgrade.getByRole('button', { name: '暂不升级' }).click()
  await upgrade.waitFor({ state: 'hidden' })
  assert.equal((await upgradeCalls()).filter(([command]) => command === 'apply_upgrade').length, applied.length)
  await page.evaluate(() => { window.openMode = 'success' })
  const beforeRegularOpen = await upgradeCalls()
  await page.getByTitle(projects[1].path, { exact: true }).click()
  await page.getByRole('heading', { name: projects[1].title }).waitFor()
  assert.deepEqual(await upgradeCalls(), beforeRegularOpen, 'An ordinary open must not enter the upgrade flow')
  assert.deepEqual(errors, [])
  console.log('PROJECT_CENTER_RENDERER', JSON.stringify({ projectCount, reopenMs, registryReadsPerReopen: 1 }))
  console.log('Project center · synthetic IPC · guarded upgrade, interrupted resume, project reopen, work restoration and diagnostics passed', browser.version(), built ? '(dist)' : '(source)')
} finally {
  await browser?.close()
  await server.close()
}
