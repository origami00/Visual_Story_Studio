// P0-06-FILE-COMPARE-TRIAL. Compare against a read-only source, then make
// two explicit edits to the synthetic project and verify the saved raw text.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { runStudio } from './studio-native.mjs'

const out = process.env.VSS_FILE_COMPARE_EVIDENCE_DIR
if (out) await mkdir(out)
const mailbox = '# 河堤上的信箱\r\n　末班船离岸时，灯塔闪了三下。\n\r\n# 回信\r林遥把信装进旧船票，写下明天的潮汐。\r\n'
const letter = '# 地址\r\n𠮷野把回信翻过来。\r邮戳下方的字母是 e\u0301，墨迹还很清楚。\n'
const revised = [mailbox.replace('三下', '四下'), letter.replace('e\u0301', 'o\u0308')]
const lf = text => text.replace(/\r\n?/gu, '\n')

await runStudio(async ({ page, request, commands, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (name, args = {}) => {
    const reply = await request(name, { projectId, ...args })
    assert.equal(reply.error, undefined, name + ' ' + reply.error)
    return reply.value
  }
  const read = async () => {
    const { works } = await call('refresh_project')
    assert.equal(works.length, 1)
    return works[0]
  }
  const start = await read()
  const { documentId } = start
  const [first] = start.chapters
  const added = await call('edit_chapters', { documentId, chapterId: first.id, expectedRevision: start.revision,
    commandId: randomUUID(), action: { kind: 'create', title: first.title } })
  const save = (chapterId, text, expectedRevision) => call('save_document', { request: {
    projectId, documentId, chapterId, text, expectedRevision, commandId: randomUUID(),
  } })
  const revision = await save(first.id, mailbox, added.work.revision)
  await save(added.selectedId, letter, revision)
  const initial = await read()
  assert.deepEqual(initial.chapters.map(c => [c.title, c.text]), [[first.title, mailbox], [first.title, letter]])
  await open()

  const dialog = page.getByRole('dialog', { name: '对照外部稿', exact: true })
  const button = (name, scope = dialog) => scope.getByRole('button', { name, exact: true })
  const area = page.locator('[data-kind=script] textarea.prose')
  const comparison = dialog.getByTestId('file-comparison')
  const state = name => comparison.and(page.locator('[data-state=' + name + ']')).waitFor()
  const alert = dialog.getByRole('alert')
  const edit = button('回正文修改')
  const resume = button('继续对照', page)
  const count = name => commands.filter(c => c === name).length
  const snap = async name => {
    if (!out) return
    await page.mouse.move(4, 4)
    await page.evaluate(() => document.fonts.ready)
    await page.screenshot({ path: join(out, name + '.png'), animations: 'disabled' })
  }

  // Only the Windows picker is replaced. Fixture bytes enter the native
  // decoder over the test pipe, never as a client-supplied argument.
  async function decode(text) {
    const markdown = text === undefined
    const source = await call('choose_manuscript_source', markdown ? {} : { testManuscriptUtf8: '\uFEFF' + text })
    assert.deepEqual(source, markdown
      ? { fileName: '退潮之前.md', text: mailbox, encoding: 'UTF-16 LE', bytes: 2 + 2 * mailbox.length }
      : { fileName: '潮痕.txt', text, encoding: 'UTF-8 BOM', bytes: 3 + Buffer.byteLength(text) })
    return source
  }
  let next, requested = 0
  const picks = []
  await page.exposeFunction('readReference', async args => {
    picks.push(args)
    assert.deepEqual(args, { projectId })
    const { text, fault } = next
    next = undefined
    if (fault === 'cancel') return { value: null }
    const value = await decode(text)
    if (fault === 'invalid') value.bytes++
    return { value }
  })
  await page.evaluate(() => {
    const run = window.testCommand
    window.testCommand = async (cmd, args) => {
      const reply = cmd === 'choose_manuscript_source' ? await window.readReference(args) : await run(cmd, args)
      if (window.pauseCommand === cmd) {
        window.pauseCommand = undefined
        const fail = await new Promise(done => { window.finishCommand = done })
        window.finishCommand = undefined
        if (fail) return { error: 'PROJECT_BUSY' }
      }
      return reply
    }
  })
  const pick = async (text, fault) => {
    requested++
    next = { text, fault }
    const label = await comparison.count() ? '重新选择' : '选择对照稿'
    await button(label).click()
  }
  const pause = async (name, action, fail = false) => {
    await page.evaluate(name => { window.pauseCommand = name }, name)
    await action()
    await page.waitForFunction(() => !!window.finishCommand)
    for (let i = 0; i < 5; i++) await page.keyboard.press('Escape')
    assert.ok(await dialog.isVisible())
    await page.evaluate(fail => window.finishCommand(fail), fail)
  }
  const marks = async (current, other) => {
    await state('different')
    await dialog.getByTestId('file-current-mark').filter({ hasText: current }).waitFor()
    assert.equal(await dialog.getByTestId('file-current-mark').textContent(), current)
    assert.equal(await dialog.getByTestId('file-other-mark').textContent(), other)
  }
  const selection = async (id, raw, part) => {
    await dialog.waitFor({ state: 'hidden' })
    await page.waitForFunction(id => {
      const el = document.activeElement
      return el.matches('textarea.prose') && el.dataset.document === id && !el.readOnly
    }, id)
    const text = lf(raw)
    const start = text.indexOf(part)
    assert.ok(start >= 0)
    assert.equal(await area.inputValue(), text)
    assert.deepEqual(await area.evaluate(el => [el.selectionStart, el.selectionEnd]), [start, start + part.length])
  }
  const again = async () => {
    const n = picks.length
    await resume.click()
    await button('选择对照稿').waitFor()
    assert.equal(picks.length, n)
    assert.equal(await comparison.count(), 0)
  }

  await button('文件', page).click()
  await page.getByRole('menuitem', { name: '对照外部稿', exact: true }).click()
  assert.equal(await button('整部作品').getAttribute('aria-pressed'), 'true')
  assert.equal(await button('选择文件夹').count(), 0)
  await button('当前章节').click()
  const beforePick = count('refresh_project')
  await pause('choose_manuscript_source', () => pick())
  await state('match')
  assert.equal(count('refresh_project'), beforePick + 1)
  assert.match(await comparison.innerText(), /正文一致/u)
  await snap('01-current')
  await pick(undefined, 'cancel')
  await dialog.getByRole('status').filter({ hasText: '取消' }).waitFor()
  await state('match')
  await pick(mailbox, 'invalid')
  await alert.waitFor()
  assert.equal(await comparison.count(), 0)
  await pick('') // A UTF-8 signature followed by zero body bytes.
  await state('different')
  await button('整部作品').click()
  assert.equal(await comparison.count(), 0)
  assert.deepEqual(await read(), initial)
  console.log('PASS current chapter, UTF-16 LE Markdown, held picker, cancellation, invalid reply and empty TXT')

  const target = revised.join('')
  await pick(target)
  await marks('三', '四')
  await snap('02-first')
  await page.keyboard.press('F7')
  await marks('e\u0301', 'o\u0308')
  await button('字符编码').click()
  assert.deepEqual(await dialog.locator('code').allTextContents(), ['U+0065 U+0301', 'U+006F U+0308'])
  await page.keyboard.press('Shift+F7')
  await marks('三', '四')
  assert.deepEqual(await dialog.locator('code').allTextContents(), ['U+4E09', 'U+56DB'])
  await button('字符编码').click()
  assert.equal(await dialog.locator('code').count(), 0)
  await button('下一处').click()
  await marks('e\u0301', 'o\u0308')
  await button('上一处').click()
  await marks('三', '四')
  await button('下一处').press('Enter')
  await marks('e\u0301', 'o\u0308')
  await snap('03-second')

  const beforeEdit = count('refresh_project')
  await pause('refresh_project', () => edit.press('Enter'), true)
  await alert.waitFor()
  await marks('e\u0301', 'o\u0308')
  assert.equal(await area.getAttribute('data-document'), first.id)
  assert.equal(count('refresh_project'), beforeEdit + 1)
  assert.ok(await edit.evaluate(el => document.activeElement === el), 'Enter must retry the edit, not reopen the picker')
  await page.keyboard.press('Enter')
  await selection(added.selectedId, letter, 'e\u0301')
  assert.equal(count('refresh_project'), beforeEdit + 2)
  assert.equal(count('save_document'), 0)
  await snap('04-writing')
  await page.keyboard.insertText('o\u0308')
  await again()
  assert.deepEqual((await read()).chapters.map(c => c.text), [mailbox, revised[1]])
  await pick(target)
  await marks('三', '四')
  await edit.click()
  await selection(first.id, mailbox, '三')
  await page.keyboard.insertText('四')
  await again()
  await pick(target)
  await state('match')
  assert.match(await comparison.innerText(), /正文一致/u)
  assert.equal(await edit.count(), 0)
  const saved = await read()
  assert.equal(saved.revision, initial.revision + 2)
  assert.deepEqual(saved.chapters.map(c => c.text), revised)
  await snap('05-match')
  console.log('PASS multiple changes, retry, same-titled chapters, whole combining sequence and two explicit rechecks')

  await page.setViewportSize({ width: 750, height: 510 })
  await button('当前章节').click()
  assert.equal(await comparison.count(), 0)
  await pick(revised[0].replace('\r\n', ''))
  await state('different')
  await snap('06-narrow')
  await edit.click()
  await selection(first.id, revised[0], '\n')
  await again()
  await pick(revised[0])
  await state('match') // Current chapter, not the whole work.
  assert.deepEqual(await read(), saved)

  const privateLine = '这行只出现在外部稿。'
  const checkStorage = async () => {
    const storage = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))
    for (const fragment of [privateLine, '退潮之前.md', '潮痕.txt', '灯塔闪了四下', '邮戳下方的字母'])
      assert.ok(!storage.includes(fragment), 'File contents and names must stay out of browser storage')
  }
  await pick(mailbox + privateLine)
  await state('different')
  await checkStorage()
  const changed = '另一次保存。\r\n' + revised[0]
  await save(first.id, changed, saved.revision)
  await edit.click()
  await alert.waitFor()
  assert.ok(await dialog.isVisible())
  assert.equal(await area.inputValue(), lf(revised[0]))
  await button('关闭').click()
  await dialog.waitFor({ state: 'hidden' })
  assert.equal(await resume.count(), 0)
  assert.equal(count('save_document'), 2)
  assert.deepEqual(picks, Array.from({ length: requested }, () => ({ projectId })))
  await checkStorage()
  assert.deepEqual(commands.filter(name => /export|^import_manuscript$|^create_work$|^edit_chapters$/u.test(name)), [])
  await open()
  const reopened = await read()
  assert.equal(reopened.revision, saved.revision + 1)
  assert.deepEqual(reopened.chapters.map(c => c.text), [changed, revised[1]])
  console.log('PASS CRLF at minimum size, saved scope, stale revision rejection, no external file writes or imports')
}, { timeoutMs: 15000 })
