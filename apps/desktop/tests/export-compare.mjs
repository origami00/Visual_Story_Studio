// Real SQLite selection, preview and TXT rendering. Simulate only the native
// folder, name conflicts and write acknowledgements. Never grant a file path.
import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { runStudio } from './studio-native.mjs'

const evidence = process.env.VSS_COMPARE_EVIDENCE_DIR
if (evidence) await mkdir(evidence)
const digest = text => createHash('sha256').update(text, 'utf8').digest('hex')
const bodies = [
  '第一章 雾里的渡口\r\n　小船停在石阶旁，雾气漫过了船头。\r\n　岸边的钟声传了很远。小满看着信上的日期，数了又数。\n',
  '第二章 回音\r　“还要再等多久？”她问。\n　堤岸后面的灯亮了又灭。\n'.repeat(160) + '　最后一班船，明天再来。\n',
]
const text = bodies.join('')
const expected = { bytes: Buffer.byteLength(text), sha256: digest(text) }
const different = text.replace('明天再来', '今天再来')
assert.equal(Buffer.byteLength(different), expected.bytes)
assert.equal(text.slice(0, 4096), different.slice(0, 4096))
assert.notEqual(digest(different), expected.sha256)

await runStudio(async ({ page, request, commands, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const imported = await request('import_manuscript', { projectId, request: {
    commandId: randomUUID(), name: '渡口的钟声',
    chapters: bodies.map((body, i) => ({ title: ['雾里的渡口', '回音'][i], text: body })),
  } })
  assert.equal(imported.error, undefined)
  const work = imported.value
  await open()
  await page.getByLabel('当前作品', { exact: true }).selectOption(work.documentId)
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, work.chapters[0].id)
  const token = randomUUID()
  const path = 'D:\\合成项目试用\\独立交稿目录'
  let destination = 'match', plan, invalid
  let writes = 0, releases = 0
  await page.exposeFunction('comparisonFolder', async (command, args) => {
    if (command === 'choose_export_directory') return { token, path }
    assert.equal((args.input ?? args).token, token)
    if (command === 'release_export_directory') { releases++; return }
    if (command === 'preview_export') {
      const reply = await request(command, { ...args, token: null })
      assert.equal(reply.error, undefined)
      const preview = reply.value
      assert.ok(preview.truncated)
      assert.deepEqual(preview.verbatim, expected)
      assert.notEqual(preview.sourceHash, expected.sha256)
      const existingDigest = destination === 'match' ? digest(text) : destination === 'different' ? digest(different) : null
      const result = { ...preview, existingDigest, conflict: destination !== 'absent' }
      plan = { request: args.request, result }
      return result
    }
    assert.equal(command, 'write_export')
    writes++
    const input = args.input
    assert.deepEqual(input.request, plan.request)
    assert.equal(input.sourceHash, plan.result.sourceHash)
    assert.equal(input.replaceDigest, plan.result.existingDigest)
    const { value } = await request('test_verbatim_digest', { request: input.request })
    assert.deepEqual(value, expected)
    const verbatim = invalid === 'hash' ? { ...value, sha256: digest(different) } : value
    return {
      jobId: input.jobId, sourceHash: input.sourceHash, count: 1, verbatim,
      bytes: invalid === 'length' ? value.bytes + 1 : value.bytes,
      path: path + '\\' + plan.result.files[0],
      recoveryPath: input.replaceDigest ? path + '\\.vss-export-recovery-' + 'a'.repeat(32) + '.bak' : null,
    }
  })
  await page.evaluate(() => {
    const invoke = window.__TAURI_INTERNALS__.invoke
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      const plan = cmd === 'preview_export' && args.token != null
      if (!plan && !['choose_export_directory', 'release_export_directory', 'write_export'].includes(cmd))
        return invoke(cmd, args)
      const result = await window.comparisonFolder(cmd, args)
      if (plan && window.pauseComparison) {
        window.pauseComparison = false
        await new Promise(resolve => { window.resumeComparison = resolve })
        window.resumeComparison = undefined
        requestAnimationFrame(() => { window.comparisonDelivered = true })
      }
      return result
    }
  })
  await page.getByTestId('open-export').click()
  const modal = page.getByRole('dialog', { name: '导出作品', exact: true })
  const role = (kind, name) => modal.getByRole(kind, { name, exact: true })
  const button = name => role('button', name)
  const start = button('开始导出')
  const recheck = button('重新核对')
  const consent = role('checkbox', '确认替换现有文件')
  const file = role('textbox', '文件名')
  const compare = state => modal.locator('.export-comparison[data-state="' + state + '"]')
  const pause = async () => {
    await page.evaluate(() => { window.pauseComparison = true; window.comparisonDelivered = false })
    await recheck.press('Enter')
    await compare('pending').waitFor()
    await page.waitForFunction(() => !!window.resumeComparison)
    assert.ok(await start.isDisabled() && await recheck.isDisabled())
    assert.ok(await recheck.evaluate(node => node === document.activeElement), 'rechecking must retain keyboard focus')
  }
  const resume = async () => {
    await page.evaluate(() => window.resumeComparison())
    await page.waitForFunction(() => window.comparisonDelivered)
  }
  const snap = async name => {
    if (evidence) await page.screenshot({ path: join(evidence, name + '.png'), animations: 'disabled' })
  }
  const checksum = async () => {
    await modal.locator('.export-checksum summary').click()
    const code = modal.locator('.export-checksum code')
    assert.equal(await code.innerText(), expected.sha256)
    assert.ok(await code.evaluate(el => el.scrollWidth <= el.clientWidth + 1))
  }
  await role('checkbox', '原样拼接正文').check()
  await modal.getByTestId('verbatim-bytes').waitFor()
  await checksum()
  assert.equal(await recheck.count(), 0)
  await button('选择文件夹').click()
  await compare('match').getByText(/同名文件内容一致/).waitFor()
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  await snap('01-match')
  await consent.check()
  assert.ok(await start.isEnabled())
  destination = 'different'
  await pause()
  await resume()
  await compare('different').getByText(/同名文件内容不同/).waitFor()
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  assert.ok(await recheck.evaluate(node => node === document.activeElement))
  await snap('02-different')
  await button('交稿核对').click()
  await modal.getByTestId('export-review-text').waitFor()
  await consent.check()
  destination = 'match'
  await pause()
  await button('返回设置').focus()
  await resume()
  await compare('match').waitFor()
  await modal.getByTestId('export-review-text').waitFor()
  assert.ok(await button('返回设置').evaluate(node => node === document.activeElement), 'refresh must respect focus moves')
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  await button('返回设置').click()
  // A change in filename during a slow refresh must discard its old result.
  await pause()
  destination = 'absent'
  await file.fill('渡口的钟声副本')
  await compare('absent').waitFor()
  await resume()
  assert.ok(await compare('absent').isVisible() && await start.isEnabled())
  assert.equal(await consent.count(), 0)
  assert.equal(writes, 0)
  await file.dispatchEvent('compositionstart')
  assert.ok(await recheck.isDisabled() && await start.isDisabled())
  await recheck.evaluate(node => node.click())
  await start.evaluate(node => node.click())
  await file.dispatchEvent('compositionend')
  assert.equal(writes, 0)
  destination = 'occupied'
  await recheck.click()
  await compare('occupied').waitFor()
  assert.equal(await consent.count(), 0)
  assert.ok(await start.isDisabled())
  assert.equal(writes, 0)
  destination = 'different'
  await page.setViewportSize({ width: 640, height: 480 })
  await file.fill('小满'.repeat(40))
  await compare('different').waitFor()
  await consent.check()
  assert.ok(await modal.evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))
  for (const el of [recheck, consent, start]) assert.ok(await el.evaluate(node => {
    const box = node.getBoundingClientRect()
    return node.contains(document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2))
  }))
  await snap('03-narrow')
  for (const fault of ['hash', 'length']) {
    invalid = fault
    await start.click()
    await modal.getByRole('alert').filter({ hasText: '无法核对导出回执' }).waitFor()
    assert.equal(await role('heading', '导出完成').count(), 0)
    assert.equal(await recheck.count(), 0)
    assert.ok(await start.isDisabled())
    await button('重新预览').click()
    await compare('different').waitFor()
    assert.ok(!await consent.isChecked() && await start.isDisabled())
    await consent.check()
  }
  invalid = undefined
  await start.click()
  await role('heading', '导出完成').waitFor()
  await checksum()
  assert.ok(await modal.locator('.export-backup').isVisible())
  await snap('04-receipt')
  await button('关闭').click()
  assert.equal(writes, 3)
  assert.equal(releases, 1)
  assert.ok(!commands.includes('write_export') && !commands.includes('choose_export_directory'))
  assert.ok(!await page.evaluate(hash => JSON.stringify([localStorage, sessionStorage]).includes(hash), expected.sha256))
  console.log('PASS synthetic destination, matching and differing tails, stale comparison, reset consent, two bad receipts and verified digest')
}, { timeoutMs: 20000 })
