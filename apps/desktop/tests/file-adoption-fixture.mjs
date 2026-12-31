// P0-06-APPLY-CHANGE-TRIAL. Only the file chooser is synthetic. These tests
// decode the selected bytes in Rust and edit two real, same-titled chapters.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'

export const lf = text => text.replace(/\r\n?/gu, '\n')

export async function adoptionFixture({ page, request, open, commands }, first, second) {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const call = async (cmd, args = {}) => {
    const reply = await request(cmd, { projectId, ...args })
    assert.equal(reply.error, undefined, cmd + ' ' + reply.error)
    return reply.value
  }
  const read = async () => {
    const { works } = await call('refresh_project')
    assert.equal(works.length, 1)
    return works[0]
  }
  const seed = await read()
  const { documentId } = seed
  const [{ id: a, title }] = seed.chapters
  const { selectedId: b, work } = await call('edit_chapters', { documentId, chapterId: a,
    expectedRevision: seed.revision, commandId: randomUUID(), action: { kind: 'create', title } })
  const write = (chapterId, text, expectedRevision, cmd = 'save_document') => call(cmd, {
    request: { projectId, documentId, chapterId, text, expectedRevision, commandId: randomUUID() },
  })
  await write(b, second, await write(a, first, work.revision))
  const initial = await read()
  assert.deepEqual(initial.chapters.map(c => [c.id, c.title, c.text]), [[a, title, first], [b, title, second]])

  let reference, picks = 0
  await page.exposeFunction('readRevision', async args => {
    picks++
    assert.deepEqual(args, { projectId })
    const text = reference
    reference = undefined
    if (text === null) return null // Cancel an explicit selection.
    assert.equal(typeof text, 'string', 'Only an explicit pick may read an external draft')
    const source = await call('choose_manuscript_source', { testManuscriptUtf8: '\uFEFF' + text })
    assert.deepEqual(source, { fileName: '潮痕.txt', text, encoding: 'UTF-8 BOM', bytes: 3 + Buffer.byteLength(text) })
    return source
  })
  const reopen = async () => {
    await open()
    await page.evaluate(() => {
      const send = window.testCommand
      window.testCommand = async (cmd, args) => cmd === 'choose_manuscript_source'
        ? { value: await window.readRevision(args) } : send(cmd, args)
    })
  }
  await reopen()

  const role = (kind, name, scope = page) => scope.getByRole(kind, { name, exact: true })
  const dialog = role('dialog', '对照外部稿')
  const prompt = role('dialog', '确认采纳此处')
  const button = (name, scope = page) => role('button', name, scope)
  const area = page.locator('[data-kind=script] textarea.prose')
  const adopt = button('采纳此处', dialog)
  const confirm = button('确认采纳', prompt)
  const resume = button('继续对照')
  const compare = async (again = false) => {
    const before = picks
    if (again) await resume.click()
    else {
      await button('文件').click()
      await role('menuitem', '对照外部稿').click()
    }
    await button('选择对照稿', dialog).waitFor()
    assert.equal(await dialog.getByTestId('file-comparison').count(), 0)
    assert.equal(picks, before)
  }
  const pick = async (text, state = 'different') => {
    const before = picks
    reference = text
    const result = dialog.getByTestId('file-comparison')
    const replacing = await result.count() > 0
    await button(replacing ? '重新选择' : '选择对照稿', dialog).click()
    // A second file may have the same comparison state as the first.
    if (replacing) await button('重新选择', dialog).and(page.locator(':enabled')).waitFor()
    if (text === null) await dialog.getByRole('status').filter({ hasText: '已取消选择' }).waitFor()
    else await result.and(page.locator('[data-state=' + state + ']')).waitFor()
    assert.equal(picks, before + 1)
  }
  const marks = async (current, other) => {
    assert.equal(await dialog.getByTestId('file-current-mark').textContent(), current)
    assert.equal(await dialog.getByTestId('file-other-mark').textContent(), other)
  }
  const selection = async (id, raw, start, selected) => {
    await dialog.waitFor({ state: 'hidden' })
    await prompt.waitFor({ state: 'hidden' })
    await page.waitForFunction(id => {
      const el = document.activeElement
      return el.matches('textarea.prose') && el.dataset.document === id && !el.readOnly
    }, id)
    assert.equal(await area.inputValue(), lf(raw))
    assert.ok(start >= 0)
    assert.deepEqual(await area.evaluate(el => [el.selectionStart, el.selectionEnd,
      el.value.slice(el.selectionStart, el.selectionEnd)]), [start, start + selected.length, selected])
  }
  const count = cmd => commands.filter(item => item === cmd).length
  const isolated = async expectedPicks => {
    assert.equal(picks, expectedPicks)
    assert.deepEqual(commands.filter(cmd => /export|^import_manuscript$|^create_work$|^edit_chapters$/u.test(cmd)), [])
    const storage = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))
    for (const fragment of ['潮痕.txt', '雾灯闪了', '钟楼里的灯']) assert.ok(!storage.includes(fragment))
  }
  return { a, b, initial, call, read, write, reopen, button, area, dialog, prompt, adopt, confirm, resume,
    compare, pick, marks, selection, count, isolated }
}
