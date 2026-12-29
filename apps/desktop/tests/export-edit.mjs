// P0-06-TXT-EDIT-TRIAL. Chromium uses the real saved SQLite works and
// native TXT comparison. Only the directory and an old file are synthetic.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { runStudio } from './studio-native.mjs'

const evidence = process.env.VSS_EXPORT_EDIT_EVIDENCE_DIR
if (evidence) await mkdir(evidence)
const lf = value => value.replace(/\r\n?/gu, '\n')
const bodies = [
  '𠮷野停下脚步。\r\n旧站台的钟还走着。\r天快亮了。\r\n末班车进站了。',
  '月台上有两张卡片。\r\n一张写着 Cafe\u0301，另一张也写着 Cafe\u0301。\n',
  '𠮷野从海边回来。\r\n' + '街灯亮了，车站外的石阶上还留着一串湿脚印。\r\n'.repeat(100) +
    '　他展开那封信。\r信封背面只有一个字，𠮷。\n',
  '　他们从旧车站出发。\r\n',
]
const chapters = bodies.map(text => ({ text, title: '车站' }))
const stem = '回程·第二稿'

await runStudio(async ({ page, request, commands, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (name, args = {}) => {
    const reply = await request(name, { projectId, ...args })
    assert.equal(reply.error, undefined, name + ' ' + reply.error)
    return reply.value
  }
  const [original] = (await call('refresh_project')).works
  const work = await call('import_manuscript', { request: { commandId: randomUUID(), name: '归途', chapters } })
  await open()
  const area = page.locator('[data-kind=script] textarea.prose')
  const select = async target => {
    await page.getByLabel('当前作品', { exact: true }).selectOption(target.documentId)
    await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id,
      target.chapters[0].id)
  }
  const modal = page.getByRole('dialog', { name: '导出作品', exact: true })
  const button = (name, scope = modal) => scope.getByRole('button', { name, exact: true })
  const check = name => modal.getByRole('checkbox', { name, exact: true })
  const exact = check('原样拼接正文')
  const consent = check('确认替换现有文件')
  const start = button('开始导出')
  const file = modal.getByRole('textbox', { name: '文件名', exact: true })
  const mark = modal.getByTestId('export-difference-mark')
  const edit = modal.getByTestId('export-edit-difference')
  const review = modal.getByTestId('export-review-text')
  const resume = button('继续核对 TXT', page)
  const snap = async name => {
    if (evidence) await page.screenshot({ path: join(evidence, name + '.png'), animations: 'disabled' })
  }
  const settle = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
  let existing, plan, active
  const issued = [], released = []
  await page.exposeFunction('editFolder', async (name, args) => {
    if (name === 'choose_export_directory') {
      assert.equal(active, undefined)
      active = randomUUID()
      issued.push(active)
      return { token: active, path: 'D:\\合成交稿目录' }
    }
    assert.ok(active)
    assert.equal(args.token, active)
    if (name === 'release_export_directory') {
      released.push(args.token)
      active = undefined
      return
    }
    assert.equal(name, 'preview_export')
    const result = await request('test_verbatim_compare', { request: args.request, token: null, existing })
    assert.equal(result.error, undefined)
    plan = { request: args.request, value: result.value }
    return result.value
  })
  await page.evaluate(() => {
    const run = window.testCommand
    window.testCommand = async (cmd, args) => {
      if (cmd === 'choose_export_directory' || cmd === 'release_export_directory' ||
          (cmd === 'preview_export' && args.token != null)) return { value: await window.editFolder(cmd, args) }
      const reply = await run(cmd, args)
      if (cmd === 'preview_export' && !args.review) window.editPlan = args.request
      if (cmd === 'refresh_project' && window.holdRefresh) {
        window.holdRefresh = false
        const fail = await new Promise(resolve => { window.finishRefresh = resolve })
        window.finishRefresh = undefined
        if (fail) return { error: 'PROJECT_BUSY' }
      }
      return reply
    }
  })
  const compare = async (old, highlight) => {
    existing = old
    await modal.getByTestId('verbatim-bytes').waitFor()
    await button('选择文件夹').click()
    await button('定位首处差异').click()
    await mark.waitFor({ state: 'attached' })
    assert.equal(await mark.textContent(), highlight)
    assert.ok(!await consent.isChecked() && await start.isDisabled())
  }
  const closed = async () => {
    await modal.waitFor({ state: 'hidden' })
    await settle()
    assert.deepEqual(released, issued)
    assert.ok(!commands.includes('write_export'))
  }
  const selection = async (index, phrase) => {
    await closed()
    await page.waitForFunction(id => {
      const field = document.activeElement
      return field?.matches('textarea.prose') && !field.readOnly && field.dataset.document === id
    }, work.chapters[index].id)
    await settle()
    const body = lf(bodies[index])
    const start = body.lastIndexOf(phrase)
    assert.ok(start >= 0)
    assert.equal(await area.inputValue(), body)
    assert.deepEqual(await area.evaluate(el => [
      document.activeElement === el, el.selectionStart, el.selectionEnd,
      el.value.slice(el.selectionStart, el.selectionEnd),
    ]), [true, start, start + phrase.length, phrase])
    await resume.waitFor()
  }
  const unbound = async () => {
    await modal.locator('[data-testid=export-summary][data-source-hash]').waitFor()
    assert.equal(await modal.locator('.export-destination .export-path[title]').count(), 0)
    assert.equal(await consent.count(), 0)
    assert.ok(await start.isDisabled())
    assert.deepEqual(released, issued)
    return page.evaluate(() => window.editPlan)
  }

  // Assembly placements have no editable main chapter, even after a real
  // variant has been saved, selected and located.
  await select(original)
  const click = name => button(name, page).click()
  const field = name => page.getByRole('textbox', { name, exact: true })
  const documents = async name => {
    await click('文稿')
    await page.getByRole('menuitem', { name, exact: true }).click()
  }
  await page.getByTestId('open-story').click()
  await click('选择模板')
  await click('创建并使用模板')
  for (const [i, title] of ['乘车', '月台', '回程'].entries()) {
    await click(i ? '新建子节点' : '新建根节点')
    await field('节点名称').fill(title)
    await click('保存节点')
    await page.locator('.node-choice').filter({ hasText: title }).first().waitFor()
  }
  await click('关闭')
  await documents('正文变体')
  await page.getByLabel('故事节点').selectOption({ label: '回程' })
  await click('新建变体')
  await field('变体名称').fill('尾声')
  await click('创建')
  await page.locator('.variant-toolbar strong').filter({ hasText: '尾声' }).waitFor()
  await field('变体正文').fill('灯亮了。')
  await click('保存正文')
  await click('返回作品')
  await documents('跨版本组稿')
  await field('文档名称').fill('返程')
  await click('加入 回程 · 尾声')
  await click('保存组稿')
  await page.getByText('已保存编排 · 第 1 版').waitFor()
  await click('导出组稿')
  await exact.check()
  await compare('灯灭了。', '亮')
  assert.ok(plan.request.assemblySourceHash)
  assert.equal(await edit.count(), 0)
  assert.equal(await button('回正文修改').count(), 0)
  await button('关闭').click()
  await closed()
  await click('返回作品')
  console.log('PASS a saved assembly can locate its difference without offering a main-editor jump')

  // The editor remains hidden while reading or browsing the overview. Its
  // real width may not return until after the first animation frame.
  await select(work)
  const whole = bodies.join('')
  for (const mode of ['总览', '阅读作品']) {
    await area.evaluate(el => el.setSelectionRange(0, 0))
    await click(mode)
    await area.waitFor({ state: 'hidden' })
    await settle()
    await page.getByTestId('open-export').click()
    await exact.check()
    await compare(whole.replace('钟还走着', '灯还亮着'), '钟')
    await edit.press('Enter')
    await selection(0, '钟')
    assert.equal(await page.getByRole('alert').count(), 0)
  }
  console.log('PASS returning to a previously hidden editor from overview and reading')

  // Select original chapters 4,3 in that order. They share a name and the
  // target scalar also occurs at the start of two different chapters.
  await page.getByTestId('open-export').click()
  await exact.check()
  await file.fill(stem)
  await button('自选章节').click()
  await button('清空选择').click()
  for (const n of [4, 3]) await check('第 ' + n + ' 章 · 车站').check()
  await compare(bodies[3] + bodies[2].replace('，𠮷。', '，𠮶。'), '𠮷')
  const originalPlan = plan.request
  assert.deepEqual(originalPlan.chapterIds, [work.chapters[3].id, work.chapters[2].id])
  assert.equal(plan.value.difference.chapterId, work.chapters[2].id)
  assert.equal(plan.value.difference.page, 2)
  assert.equal(await edit.count(), 1, 'the located main chapter needs a 回正文修改 button')
  assert.ok(await button('回正文修改').isEnabled())
  await button('上一段').click()
  await review.waitFor()
  assert.equal(await mark.count(), 0)
  assert.equal(await edit.count(), 0)
  await button('定位首处差异').press('Enter')
  await mark.waitFor()

  // The first real refresh loses its response. A second one arrives late.
  // While waiting, neither a duplicate activation nor Esc may move the user.
  const refreshes = () => commands.filter(name => name === 'refresh_project').length
  const previous = await review.textContent()
  // The chapter number field can own a pending IME composition. Its Esc
  // must not dismiss review or let the return button read a new revision.
  const order = modal.getByLabel('交稿序号')
  const beforeComposition = refreshes()
  await order.focus()
  await order.dispatchEvent('compositionstart')
  assert.ok(await edit.isDisabled())
  await order.dispatchEvent('keydown', { key: 'Escape', keyCode: 229, isComposing: true, cancelable: true })
  await edit.evaluate(el => el.click())
  assert.equal(await mark.textContent(), '𠮷')
  assert.equal(refreshes(), beforeComposition)
  await order.dispatchEvent('compositionend')
  assert.ok(await edit.isEnabled())
  await consent.check()
  assert.ok(await start.isEnabled())
  for (const fail of [true, false]) {
    const before = refreshes()
    await page.evaluate(() => { window.holdRefresh = true })
    await edit.press('Enter')
    await page.waitForFunction(() => !!window.finishRefresh)
    assert.ok(await edit.isDisabled() && await start.isDisabled() && !await consent.isChecked())
    await settle()
    for (let i = 0; i < 5; i++) await page.keyboard.press('Escape')
    assert.ok(await modal.isVisible(), 'Repeated Escape during refresh must not dismiss a disabled dialog')
    await button('关闭').evaluate(el => el.click())
    await edit.evaluate(el => el.click())
    await settle()
    assert.equal(await review.textContent(), previous)
    assert.equal(await area.getAttribute('data-document'), work.chapters[0].id)
    assert.equal(refreshes(), before + 1)
    assert.equal(active, issued.at(-1))
    await page.evaluate(fail => window.finishRefresh(fail), fail)
    if (fail) {
      await modal.getByRole('alert').filter({ hasText: '未能确认' }).waitFor()
      assert.equal(await review.textContent(), previous)
      assert.equal(await mark.textContent(), '𠮷')
      assert.ok(await edit.isEnabled() && !await consent.isChecked() && await start.isDisabled())
      assert.equal(await area.getAttribute('data-document'), work.chapters[0].id)
      await settle()
      assert.ok(await mark.evaluate(el => {
        const box = el.closest('pre').getBoundingClientRect()
        const glyph = el.getBoundingClientRect()
        return glyph.top >= box.top && glyph.bottom <= box.bottom
      }), 'The retry message must not hide the difference')
      assert.ok(await edit.evaluate(el => document.activeElement === el), 'Enter should retry the failed return')
      await snap('01-retry')
    }
  }
  await selection(2, '𠮷')
  assert.ok(await area.evaluate(el => el.scrollTop > 0))
  await snap('02-selected')
  await resume.click()
  assert.deepEqual(await unbound(), originalPlan)
  assert.equal(await file.inputValue(), stem)
  assert.ok(await exact.isChecked())
  await snap('03-resume')
  await button('关闭').click()
  await closed()
  assert.equal(await resume.count(), 0)
  console.log('PASS delayed refresh, retry without consent, reordered namesakes and explicit continuation without a folder')

  const ordinary = async () => {
    await area.press('Control+Shift+e')
    const request = await unbound()
    assert.deepEqual(request.chapterIds, work.chapters.map(ch => ch.id))
    assert.equal(await file.inputValue(), '')
    assert.ok(!await exact.isChecked())
    await exact.check()
  }
  // The byte within a combining accent marks only that scalar in the
  // preview. In the editable text the entire grapheme must be selected.
  await ordinary()
  await file.fill('另一次核对')
  await compare(whole.replace('也写着 Cafe\u0301', '也写着 Cafe\u0300'), '\u0301')
  await edit.click()
  await selection(1, 'e\u0301')
  // Ctrl+Shift+E opens a new export, even while a continuation is available.
  await page.setViewportSize({ width: 750, height: 510 })
  await ordinary()
  await compare(whole.replace('天快亮了。\r\n', '天快亮了。\r?'), '\r\n')
  await edit.press('Space')
  await selection(0, '\n')
  await ordinary()
  await compare(whole + '附记', '')
  await edit.click()
  await selection(3, '')
  const saved = async () => (await call('refresh_project')).works.find(w => w.documentId === work.documentId)
  assert.deepEqual(await saved(), work)
  console.log('PASS complete combining sequence, CRLF as one LF, EOF caret, fresh export shortcut and unchanged work')

  // A second SQLite save after preview makes the selection stale. Keep
  // the review open and never apply the old position to the changed text.
  await ordinary()
  await compare(whole.replace('钟还走着', '灯还亮着'), '钟')
  await consent.check()
  const text = '另一处先保存的版本。\n' + bodies[0]
  const revision = await call('save_document', { request: {
    projectId, documentId: work.documentId, chapterId: work.chapters[0].id, text,
    expectedRevision: work.revision, commandId: randomUUID(),
  } })
  await edit.click()
  await modal.getByRole('alert').waitFor()
  assert.ok(await start.isDisabled() && !await consent.isChecked())
  assert.equal(await area.getAttribute('data-document'), work.chapters[3].id)
  await button('关闭').click()
  await closed()
  const latest = await saved()
  assert.equal(latest.revision, revision)
  assert.equal(latest.chapters[0].text, text)
  assert.ok(!commands.some(cmd => ['write_export', 'save_document', 'reveal_export'].includes(cmd)))
  console.log('PASS stale chapter rejected, all synthetic folder tokens released and no file written')
}, { timeoutMs: 15000 })
