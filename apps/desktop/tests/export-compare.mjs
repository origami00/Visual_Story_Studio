// Real SQLite selection, UTF-8 comparison, preview and TXT rendering. Model
// the folder, existing bytes and write acknowledgements without a file path.
import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { runStudio } from './studio-native.mjs'

const evidence = process.env.VSS_COMPARE_EVIDENCE_DIR
if (evidence) await mkdir(evidence)
const digest = text => createHash('sha256').update(text, 'utf8').digest('hex')
// The CR at scalar 2048 keeps its LF on the first review page. Only that
// first page has a supplementary character. The remaining pages are BMP.
const echo = '第二章 回音\r　“还要再等多久？”她问。\n　堤岸后面的灯亮了又灭。\n'
const firstPage = echo.repeat(60) + '第二章 回音🛶\r\n'
const rest = echo.slice('第二章 回音\r'.length) + echo.repeat(99) + '　最后一班船，明天再来。\n'
const pages = [firstPage, rest.slice(0, 2048), rest.slice(2048)]
assert.deepEqual(pages.map(part => [...part].length), [2049, 2048, 1358])
const bodies = [
  '第一章 雾里的渡口\r\n　小船停在石阶旁，雾气漫过了船头。\r\n　岸边的钟声传了很远。小满看着信上的日期，数了又数。\n',
  pages.join(''),
]
const text = bodies.join('')
const expected = { bytes: Buffer.byteLength(text), sha256: digest(text) }
const different = text.replace('明天再来', '今天再来')
assert.equal(Buffer.byteLength(different), expected.bytes)
assert.equal([...text].slice(0, 4096).join(''), [...different].slice(0, 4096).join(''))
assert.notEqual(digest(different), expected.sha256)
// Compare fixture bytes independently of the Rust locator, including the
// fourth byte of the canoe emoji and the second byte of a CRLF pair.
const examples = {
  different: { existing: different, mark: '明', kind: 'changed', byteOffset: 15225, page: 3, line: 481, column: 8 },
  emoji: { existing: text.replace('🛶', '🛷'), mark: '🛶', kind: 'changed', byteOffset: 5818, page: 1, line: 181, column: 7 },
  newline: { existing: text.replace('🛶\r\n', '🛶\r?'), mark: '\r\n', kind: 'changed', byteOffset: 5820, page: 1, line: 181, column: 8 },
  shorter: { existing: bodies[0] + firstPage, mark: '　', kind: 'existingShorter', byteOffset: 5821, page: 2, line: 182, column: 1 },
  longer: { existing: text + '附记', mark: '', kind: 'existingLonger', byteOffset: 15241, page: 3, line: 482, column: 1 },
}
for (const { existing, byteOffset } of Object.values(examples)) {
  const a = Buffer.from(text), b = Buffer.from(existing)
  assert.ok(a.subarray(0, byteOffset).equals(b.subarray(0, byteOffset)))
  assert.notEqual(a[byteOffset], b[byteOffset])
}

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
  let token, chooser = 'pick'
  const path = 'D:\\合成项目试用\\独立交稿目录'
  let destination = 'match', plan, invalid
  let writes = 0, releases = 0
  await page.exposeFunction('comparisonFolder', async (command, args) => {
    if (command === 'choose_export_directory') {
      if (chooser === 'cancel') return null
      if (chooser === 'reject') throw Error('请选择项目目录之外的文件夹。')
      token = randomUUID()
      return { token, path }
    }
    assert.equal((args.input ?? args).token, token)
    if (command === 'release_export_directory') { releases++; return }
    if (command === 'preview_export') {
      const fixture = examples[destination]
      const existing = destination === 'match' ? text : fixture?.existing
      const reply = existing === undefined
        ? await request(command, { ...args, token: null })
        : await request('test_verbatim_compare', { request: args.request, token: null, existing })
      assert.equal(reply.error, undefined)
      const result = reply.value
      assert.ok(result.truncated)
      assert.equal(result.sample, [...text].slice(0, 4096).join(''))
      assert.deepEqual(result.verbatim, expected)
      assert.notEqual(result.sourceHash, expected.sha256)
      assert.equal(result.conflict, existing !== undefined)
      assert.equal(result.existingDigest, existing === undefined ? null : digest(existing))
      if (fixture) {
        const { kind, byteOffset, page, line, column } = fixture
        const pageStartByte = Buffer.byteLength(bodies[0] + pages.slice(0, page - 1).join(''))
        assert.deepEqual(result.difference, {
          kind, byteOffset, chapterId: work.chapters[1].id, page, pageStartByte, line, column,
        })
      } else assert.equal(Object.hasOwn(result, 'difference'), false)
      if (destination === 'occupied') result.conflict = true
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
  const locate = button('定位首处差异')
  const info = modal.getByTestId('export-difference-info')
  const review = modal.getByTestId('export-review-text')
  const mark = review.locator('mark[data-testid=export-difference-mark]')
  const consent = role('checkbox', '确认替换现有文件')
  const file = role('textbox', '文件名')
  const compare = state => modal.locator('.export-comparison[data-state="' + state + '"]')
  const clear = async () => {
    assert.equal(await mark.count(), 0)
    assert.equal(await info.count(), 0)
    assert.equal(await locate.count(), 0)
  }
  const reachable = node => {
    const box = node.getBoundingClientRect()
    return node.contains(document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2))
  }
  const jump = async key => {
    const { kind, byteOffset, page: number, line, column, mark: highlight } = examples[key]
    const content = pages[number - 1].replace(/\r(?!\n)/gu, '\n')
    await locate.press('Enter')
    await mark.waitFor({ state: 'attached' })
    assert.equal(await info.getAttribute('data-kind'), kind)
    const label = await info.textContent()
    assert.ok(label.includes('第 ' + (byteOffset + 1) + ' 字节'), label)
    assert.ok(label.includes('第 ' + line + ' 行第 ' + column + ' 列'), label)
    const row = role('listbox', '按交稿顺序核对').getByRole('option', { selected: true })
    assert.equal(await row.getAttribute('aria-posinset'), '2')
    assert.equal(await role('textbox', '交稿序号').inputValue(), '2')
    assert.equal(await role('navigation', '本章片段').getByRole('status').textContent(), number + ' / 3')
    assert.equal(await review.textContent(), content)
    assert.equal(await mark.textContent(), highlight)
    const offset = await mark.evaluate(el => {
      const range = document.createRange()
      range.selectNodeContents(el.closest('pre'))
      range.setEndBefore(el)
      return range.toString().length
    })
    assert.equal(offset, highlight ? content.indexOf(highlight) : content.length)
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
    assert.ok(await review.evaluate(el => el === document.activeElement))
    if (key === 'different') {
      assert.ok(await mark.evaluate(reachable), 'The highlighted character must be on screen after the jump')
    }
    assert.ok(await start.isDisabled() && !await consent.isChecked())
    assert.equal(writes, 0)
  }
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
  await clear()
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  await snap('01-match')
  await consent.check()
  assert.ok(await start.isEnabled())
  // Cancelling keeps the visible destination. A rejection drops it. Neither
  // may carry a previous replacement decision into a later attempt.
  chooser = 'cancel'
  await button('选择文件夹').click()
  await button('选择文件夹').and(modal.locator(':enabled')).waitFor()
  assert.ok(await compare('match').isVisible() && !await consent.isChecked() && await start.isDisabled())
  await consent.check()
  chooser = 'reject'
  await button('选择文件夹').click()
  await modal.getByRole('alert').filter({ hasText: '请选择项目目录之外' }).waitFor()
  assert.equal(await modal.locator('.export-comparison').count(), 0)
  assert.equal(await consent.count(), 0)
  assert.ok(await start.isDisabled())
  assert.equal(releases, 1)
  chooser = 'pick'
  await button('选择文件夹').click()
  await compare('match').waitFor()
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  await consent.check()
  destination = 'different'
  await pause()
  await resume()
  await compare('different').getByText(/同名文件内容不同/).waitFor()
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  assert.ok(await recheck.evaluate(node => node === document.activeElement))
  await snap('02-different')
  await jump('different')
  await snap('05-difference')
  const segment = role('navigation', '本章片段').getByRole('status')
  const previous = button('上一段'), next = button('下一段')
  await previous.press('Enter')
  await segment.filter({ hasText: '2 / 3' }).waitFor()
  assert.ok(await previous.evaluate(el => el === document.activeElement), 'keep focus while stepping through the text')
  assert.equal(await mark.count(), 0)
  await next.press('Enter')
  await mark.waitFor({ state: 'attached' })
  assert.ok(await next.isDisabled() && await next.evaluate(el => el === document.activeElement))
  await page.keyboard.press('Enter')
  assert.equal(await segment.textContent(), '3 / 3')
  await previous.press('Enter')
  await button('返回设置').focus()
  await segment.filter({ hasText: '2 / 3' }).waitFor()
  assert.ok(await button('返回设置').evaluate(el => el === document.activeElement))
  await jump('different')
  await role('listbox', '按交稿顺序核对').getByRole('option').first().click()
  await review.filter({ hasText: '雾里的渡口' }).waitFor()
  assert.equal(await role('textbox', '交稿序号').inputValue(), '1')
  assert.equal(await mark.count(), 0)
  await jump('different')
  await consent.check()
  destination = 'match'
  await pause()
  await clear()
  await button('返回设置').focus()
  await resume()
  await compare('match').waitFor()
  await review.waitFor()
  await clear()
  assert.ok(await button('返回设置').evaluate(node => node === document.activeElement), 'refresh must respect focus moves')
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  await button('返回设置').click()
  for (const key of ['emoji', 'newline', 'shorter', 'longer']) {
    destination = key
    await recheck.click()
    await compare('different').waitFor()
    await jump(key)
    await review.dispatchEvent('keydown', { key: 'Escape', repeat: true, cancelable: true })
    assert.ok(await review.isVisible())
    await review.press('Escape')
    await file.waitFor()
    assert.ok(await locate.evaluate(el => el === document.activeElement))
  }
  // A change in filename during a slow refresh must discard its old result.
  await pause()
  destination = 'absent'
  await file.fill('渡口的钟声副本')
  await compare('absent').waitFor()
  await resume()
  assert.ok(await compare('absent').isVisible() && await start.isEnabled())
  await clear()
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
  await clear()
  assert.equal(await consent.count(), 0)
  assert.ok(await start.isDisabled())
  assert.equal(writes, 0)
  destination = 'different'
  await page.setViewportSize({ width: 640, height: 480 })
  await file.fill('小满'.repeat(40))
  await compare('different').waitFor()
  assert.ok(await locate.evaluate(reachable))
  await jump('different')
  await snap('06-narrow-difference')
  await button('返回设置').click()
  await consent.check()
  assert.ok(await modal.evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))
  for (const el of [locate, recheck, consent, start]) assert.ok(await el.evaluate(reachable))
  await snap('03-narrow')
  for (const fault of ['hash', 'length']) {
    invalid = fault
    await start.click()
    await modal.getByRole('alert').filter({ hasText: '无法核对导出回执' }).waitFor()
    await clear()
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
  assert.equal(releases, 2)
  assert.ok(!commands.includes('write_export') && !commands.includes('choose_export_directory'))
  assert.ok(!await page.evaluate(hash => JSON.stringify([localStorage, sessionStorage]).includes(hash), expected.sha256))
  console.log('PASS synthetic destination, real TXT first differences across pages, CRLF, emoji and EOF, stale comparison, reset consent, two bad receipts and verified digest')
}, { timeoutMs: 20000 })
