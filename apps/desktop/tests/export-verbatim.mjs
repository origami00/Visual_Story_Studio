// Exercise a real saved work through the Chromium + SQLite test transport.
// Native rendering is inspected in memory, never given a destination path.
import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { runStudio } from './studio-native.mjs'

const evidence = process.env.VSS_VERBATIM_EVIDENCE_DIR
if (evidence) await mkdir(evidence)
const sha = text => createHash('sha256').update(text, 'utf8').digest('hex')
const display = text => text.replace(/\r(?!\n)/gu, '\n')
const bodies = ['　灯下。\r旧船票\t𠮷👩‍💻', '', '', '　 \r\n', '在这里。\n尾。\r']
const titles = ['渡口', '空章', '空章', '留白', '回信']
const stem = '重新合稿'

await runStudio(async ({ page, request, commands, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (name, args) => {
    const reply = await request(name, args)
    assert.equal(reply.error, undefined, name + ' ' + reply.error)
    return reply.value
  }
  const work = await call('import_manuscript', { projectId, request: {
    commandId: randomUUID(), name: '渡轮靠岸',
    chapters: bodies.map((text, i) => ({ title: titles[i], text })),
  } })
  await open()
  await page.getByLabel('当前作品', { exact: true }).selectOption(work.documentId)
  await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, work.chapters[0].id)
  const modal = page.getByRole('dialog', { name: '导出作品', exact: true })
  const role = (kind, name) => modal.getByRole(kind, { name, exact: true })
  const button = name => role('button', name)
  const check = name => role('checkbox', name)
  const format = role('combobox', '导出格式')
  const separator = role('combobox', '章节分隔')
  const newline = role('combobox', '正文换行符')
  const file = role('textbox', '文件名')
  const exact = check('原样拼接正文')
  const ready = modal.locator('[data-testid=export-summary][data-source-hash]')
  const sample = modal.getByTestId('export-sample')
  const snapshot = async name => {
    if (evidence) await page.screenshot({ path: join(evidence, name + '.png'), animations: 'disabled' })
  }
  const options = {
    format: 'txt', split: true, includeWork: true, includeChapter: true, separation: 'rule',
    indent: true, lineEnding: 'crlf', bom: true,
  }
  const pref = 'vss.writer.export.preferences.v1'
  await page.evaluate(({ pref, options }) => {
    localStorage.setItem(pref, JSON.stringify(options))
    const call = window.testCommand
    window.testCommand = async (command, args) => {
      const reply = await call(command, args)
      if (command === 'preview_export' && !args.review) window.lastPlan = { req: args.request, plan: reply.value }
      return reply
    }
  }, { pref, options })
  const render = async order => {
    await ready.waitFor()
    const { req, plan } = await page.evaluate(() => window.lastPlan)
    const body = order.map(i => bodies[i]).join('')
    assert.deepEqual(req.chapterIds, order.map(i => work.chapters[i].id))
    assert.equal(plan.sample, body)
    assert.equal(await sample.textContent(), display(body))
    assert.equal(await ready.getAttribute('data-source-hash'), plan.sourceHash)
    assert.deepEqual(await call('test_verbatim_digest', { request: req }),
      { bytes: Buffer.byteLength(body), sha256: sha(body) })
    return req
  }
  await page.getByTestId('open-export').click()
  await ready.waitFor()
  assert.equal(await exact.isChecked(), false)
  const labels = ['每章单独成文件', '作品名', '章节名', '补齐首行缩进', '写入 UTF-8 BOM']
  for (const label of labels) assert.ok(await check(label).isChecked())
  await exact.focus()
  await exact.press('Space')
  for (const label of labels) {
    assert.ok(await check(label).isDisabled())
    assert.ok(!(await check(label).isChecked()))
  }
  for (const combo of [format, separator, newline]) assert.ok(await combo.isDisabled())
  await file.fill(stem)
  const initial = await render([0, 1, 2, 3, 4])
  assert.equal(initial.options.fileStem, stem)
  assert.equal(await modal.getByTestId('export-files').locator('li').textContent(), stem + '.txt')
  assert.ok(await sample.evaluate(el => {
    const node = el.firstChild
    const r = document.createRange()
    const y = at => {
      r.setStart(node, at)
      r.setEnd(node, at + 1)
      return r.getBoundingClientRect().top
    }
    return y(node.textContent.indexOf('旧')) > y(node.textContent.indexOf('灯'))
  }), 'the lone CR must produce a visible line break')
  await snapshot('01-exact')
  await exact.uncheck()
  await ready.waitFor()
  for (const label of labels) assert.ok(await check(label).isChecked())
  assert.equal(await file.inputValue(), stem)
  assert.equal(await separator.inputValue(), 'rule')
  assert.equal(await newline.inputValue(), 'crlf')
  assert.equal(await modal.getByTestId('export-files').locator('li').count(), 5)
  await format.selectOption('markdown')
  assert.equal(await exact.count(), 0)
  await format.selectOption('txt')
  assert.equal(await exact.isChecked(), false)
  await check('每章单独成文件').uncheck()
  for (const label of labels.slice(1)) await check(label).uncheck()
  await newline.selectOption('original')
  await separator.selectOption('none')
  await ready.waitFor()
  assert.equal((await page.evaluate(() => window.lastPlan.plan.sample)), bodies.join('\n'))
  await exact.check()
  await button('自选章节').click()
  await modal.locator('[data-move=up]').last().click()
  await render([0, 1, 2, 4, 3])
  await button('清空选择').click()
  assert.ok(await button('交稿核对').isDisabled())
  for (const i of [1, 2]) await check('第 ' + (i + 1) + ' 章 · ' + titles[i]).check()
  await render([1, 2])
  await modal.getByText(/将导出 0 字节/).waitFor()
  await snapshot('02-empty')
  await check('第 4 章 · 留白').check()
  await render([1, 2, 3])
  assert.equal(await modal.getByText(/将导出 0 字节/).count(), 0)
  await button('整部作品').click()
  await page.setViewportSize({ width: 640, height: 480 })
  await render([0, 1, 2, 3, 4])
  await exact.scrollIntoViewIfNeeded()
  assert.ok(await modal.evaluate(el => el.scrollWidth <= el.clientWidth + 1))
  await snapshot('03-small')
  await button('关闭').click()
  await modal.waitFor({ state: 'hidden' })
  await page.getByTestId('open-export').click()
  await ready.waitFor()
  assert.equal(await exact.isChecked(), false)
  assert.equal(await file.inputValue(), '')
  assert.deepEqual(await page.evaluate(k => JSON.parse(localStorage.getItem(k)), pref), options)
  await button('关闭').click()
  assert.deepEqual((await call('refresh_project', { projectId })).works.find(w => w.id === work.id), work)
  assert.ok(!commands.includes('choose_export_directory') && !commands.includes('write_export'))
  console.log('PASS verbatim selection order, exact CR and UTF-8 bytes, 0-byte vs whitespace, settings, narrow layout and unchanged source')
}, { timeoutMs: 30000 })
