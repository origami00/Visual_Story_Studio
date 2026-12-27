// Chromium with synthetic IPC. Native tests cover the physical SQLite reader.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'
import { chromiumExecutable } from './studio-native.mjs'

const server = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false, watch: null } })
await server.listen()
const browser = await chromium.launch({
  executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH || chromiumExecutable(),
  headless: true,
})
const page = await browser.newPage({ viewport: { width: 1160, height: 830 } })
const errors = []
page.on('pageerror', error => errors.push(error.message))
const url = `http://127.0.0.1:${server.httpServer.address().port}/tests/preservation-fixture.html`

try {
  await page.goto(url)
  const source = page.getByLabel('保全记录', { exact: true })
  const chooseCopy = page.getByRole('button', { name: '选择恢复出的独立副本并核验' })
  const chooseChapter = page.getByRole('button', { name: '第一章', exact: true })
  const compare = page.getByRole('button', { name: '核验并对照' })
  const left = page.getByLabel('左栏检查点')
  const right = page.getByLabel('右栏版本')
  const reader = page.getByTestId('history-compare')
  const next = reader.getByRole('button', { name: '下一页正文' })
  const original = await page.evaluate(() => window.preservationFixture.state())

  await source.selectOption('backup')
  await chooseCopy.click()
  await page.getByRole('button', { name: '核验小说 · 小说正文', exact: true }).click()
  await chooseChapter.click()
  assert.equal(await left.locator('option[value=elsewhere]').count(), 0)
  assert.equal(await compare.isDisabled(), true)
  await left.selectOption('history')
  assert.equal(await right.locator('option[value=history]').count(), 0)
  await compare.click()
  await reader.getByText('保全时的当前稿 · 修订 5', { exact: true }).waitFor()
  const complete = { left: '', right: '' }
  do {
    for (const side of ['left', 'right']) {
      complete[side] += (await reader.getByTestId(`history-compare-${side}`).locator('.hc-text').allTextContents()).join('')
    }
    if (await next.isDisabled()) break
    await next.click()
  } while (true)
  assert.deepEqual(complete, { left: original.historical, right: original.current })

  await right.selectOption('history-2')
  assert.equal(await reader.count(), 0)
  await compare.click()
  await reader.getByText('历史检查点 2', { exact: true }).waitFor()
  assert.equal((await reader.getByTestId('history-compare-right').locator('.hc-text').allTextContents()).join(''), original.secondHistory)
  await page.getByText('来源与版本证据', { exact: true }).click()
  await page.getByText('history-2', { exact: true }).waitFor()
  await page.getByText('a'.repeat(64), { exact: true }).waitFor()
  const firstRequests = (await page.evaluate(() => window.preservationFixture.state())).calls
    .filter(call => call.args.request?.kind === 'compare').map(call => call.args)
  assert.equal(firstRequests.length, 2)
  assert.equal(firstRequests[0].source.copyToken, 'native-readonly-token')
  assert.equal(firstRequests[1].request.pair.rightHistoryId, 'history-2')
  assert.deepEqual(Object.keys(firstRequests[1].request.pair).sort(), ['leftHistoryId', 'rightHistoryId', 'target', 'unitId'])
  assert.equal(firstRequests[1].request.pair.unitId, 'chapter')

  await page.evaluate(() => window.preservationFixture.failCompare('RECOVERY_COMPARE_BUDGET'))
  await compare.click()
  await page.getByRole('alert').filter({ hasText: '合计超过 4 MiB' }).waitFor()
  assert.equal(await reader.count(), 0)
  assert.equal(await page.getByLabel('核验文本').isVisible(), true)
  await page.evaluate(() => window.preservationFixture.failCompare('badDigest'))
  await compare.click()
  await page.getByRole('alert').filter({ hasText: '只读文本校验未通过' }).waitFor()
  assert.equal(await reader.count(), 0)
  assert.equal(await page.getByLabel('核验文本').isVisible(), true)
  await page.evaluate(() => window.preservationFixture.failCompare(''))
  await compare.click()
  await reader.getByText('历史检查点 2', { exact: true }).waitFor()

  await source.selectOption('backup-archived')
  await reader.waitFor({ state: 'detached' })
  assert.equal(await left.count(), 0)
  await page.getByRole('button', { name: '核验登记位置的副本' }).click()
  const archived = page.getByRole('button', { name: '核验小说 · 小说正文 · 已归档', exact: true })
  await archived.click()
  await chooseChapter.click()
  await left.selectOption('history')
  await compare.click()
  await reader.getByText('历史检查点 1', { exact: true }).waitFor()
  await page.getByText('来源与版本证据', { exact: true }).click()
  await page.getByText('b'.repeat(64), { exact: true }).waitFor()

  await page.evaluate(() => window.preservationFixture.failCompare('wrongSource'))
  await compare.click()
  await page.getByRole('alert').filter({ hasText: '已变化' }).waitFor()
  assert.equal(await reader.count(), 0)
  assert.equal(await chooseChapter.count(), 0)

  await page.evaluate(() => window.preservationFixture.failCompare(''))
  await page.getByRole('button', { name: '核验登记位置的副本' }).click()
  await archived.click()
  await chooseChapter.click()
  await left.selectOption('history')
  await page.evaluate(() => window.preservationFixture.hold())
  await compare.click()
  assert.equal(await source.isDisabled(), true)
  await page.evaluate(() => window.preservationFixture.close())
  assert.equal(await reader.count(), 0)
  await page.evaluate(() => window.preservationFixture.release())
  await page.getByText('已返回项目库，原登记未变', { exact: true }).waitFor()
  const final = await page.evaluate(() => window.preservationFixture.state())
  assert.equal(final.outputs.length, 0)
  assert.equal(final.calls.some(call => call.command === 'backup_release'), true)
  assert.equal(final.calls.some(call => call.command === 'backup_cancel'), true)

  const fallback = await browser.newPage({ viewport: { width: 1160, height: 830 } })
  fallback.on('pageerror', error => errors.push(error.message))
  await fallback.route('**/src/HistoryCompare.tsx*', route => route.abort())
  await fallback.goto(url)
  await fallback.getByLabel('保全记录', { exact: true }).selectOption('backup')
  await fallback.getByRole('button', { name: '核验登记位置的副本' }).click()
  await fallback.getByRole('button', { name: '核验小说 · 小说正文', exact: true }).click()
  await fallback.getByRole('button', { name: '第一章', exact: true }).click()
  await fallback.getByLabel('左栏检查点').selectOption('history')
  await fallback.getByRole('button', { name: '核验并对照' }).click()
  await fallback.getByRole('alert').filter({ hasText: '未能载入差异对照工具' }).waitFor()
  assert.equal(await fallback.getByLabel('历史检查点 1原文', { exact: true }).textContent(), original.historical)
  const raw = fallback.getByLabel('保全时的当前稿 · 修订 5原文', { exact: true })
  let completeFallback = await raw.textContent()
  const nextRaw = fallback.getByRole('button', { name: '保全时的当前稿 · 修订 5下一页', exact: true })
  while (!await nextRaw.isDisabled()) {
    await nextRaw.click()
    completeFallback += await raw.textContent()
  }
  assert.equal(completeFallback, original.current)
  assert.equal(await fallback.getByLabel('核验文本').isVisible(), true)
  assert.deepEqual(errors, [])
  console.log('PASS preserved comparison: exact paged text, two checkpoints, archive, budget, source proof, guarded close and original text fallback')
} finally {
  await browser.close()
  await server.close()
}
