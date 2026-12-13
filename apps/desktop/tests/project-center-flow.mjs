// P0-06-PROJECT-CENTER · run from apps/desktop. Never open an actual project.
import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer } from 'vite'

const evidence = process.env.VSS_CENTER_EVIDENCE_DIR
const edge = 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'
const projectId = n => '11111111-2222-4333-8444-' + String(n).padStart(12, '0')
const projectCount = process.env.VSS_LARGE_PROJECT_SCALE === 'extended' ? 2048 : 28
const projects = Array.from({ length: projectCount }, (_, i) => ({
  id: projectId(i),
  title: i < 2 ? '渡口手记' : i === 26 ? 'ＡＢＣ · 远山' : '北方档案 ' + i,
  path: 'F:\\Synthetic\\分区' + i + '\\草稿\\' + '北方工作室'.repeat(i === 26 ? 20 : 1),
}))

const server = await createServer({
  root: fileURLToPath(new URL('../', import.meta.url)), configFile: false, logLevel: 'error',
  server: { host: '127.0.0.1', port: 0, hmr: false, watch: null },
})
let browser
try {
  await server.listen()
  browser = await chromium.launch({ headless: true, executablePath: process.env.VSS_EDGE_PATH || (existsSync(edge) ? edge : undefined) })
  const page = await browser.newPage({ viewport: { width: 1152, height: 760 } })
  page.setDefaultTimeout(10000)
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.addInitScript(projects => {
    window.calls = []
    window.openMode = 'fail'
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
        if (command === 'mark_editor_ready' || command === 'close_project' || command === 'cancel_upgrade') return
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
        if (command === 'open_recent') {
          if (window.openMode === 'fail') throw Error('原目录不可访问。')
          if (window.openMode === 'upgrade') throw 'VSS_UPGRADE_REQUIRED:' + args.id + ':4'
          return { ...projects.find(item => item.id === args.id), works: [], drafts: [] }
        }
        if (command === 'prepare_upgrade') {
          const { title, path } = projects.find(item => item.id === args.projectId)
          return { token: 'confirmed-only', title, path, from: 4, to: 6, bytes: 8192 }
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
  await page.evaluate(() => { window.openMode = 'upgrade' })
  await center.getByRole('button', { name: '打开项目', exact: true }).click()
  const upgrade = page.getByRole('dialog', { name: '升级开发项目' })
  await upgrade.waitFor()
  assert.equal(await upgrade.getByRole('button', { name: '备份并升级' }).isDisabled(), true)
  await upgrade.getByRole('button', { name: '暂不升级' }).click()
  await center.waitFor()
  await btn('最近打开').click()
  assert.equal(await center.locator('[data-project-id]').count(), 0)
  assert.deepEqual(await page.evaluate(() => window.calls.filter(([cmd]) =>
    ['prepare_upgrade', 'apply_upgrade', 'cancel_upgrade'].includes(cmd))),
  [['prepare_upgrade', { projectId: projectId(26) }], ['cancel_upgrade', { token: 'confirmed-only' }]])
  await page.evaluate(() => { window.openMode = 'success' })
  await btn('已固定').click()
  await visible(26)
  await center.getByRole('button', { name: '打开项目', exact: true }).click()
  await center.waitFor({ state: 'hidden' })
  await page.getByRole('heading', { name: projects[26].title }).waitFor()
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
  await open()
  await btn('最近打开').click()
  await visible(26)
  assert.deepEqual(await scans(), [])
  assert.doesNotMatch(await page.evaluate(() => localStorage.getItem('vss.writer.project-center.v1')), /Synthetic|远山|草稿/)
  await btn('全部项目').click()
  await search.fill('渡口')
  await pick(1).click()
  await btn('诊断项目').click()
  assert.deepEqual(await scans(), [['diagnose_project', { projectId: projectId(1) }]])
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
  assert.deepEqual(await scans(), [['diagnose_project', { projectId: projectId(1) }]])
  assert.deepEqual(errors, [])
  console.log('PROJECT_CENTER_RENDERER', JSON.stringify({ projectCount, reopenMs, registryReadsPerReopen: 1 }))
  console.log('Project center · real application entry, synthetic IPC, upgrade cancellation, successful open, work restoration, storage and late diagnostics passed', browser.version())
} finally {
  await browser?.close()
  await server.close()
}
