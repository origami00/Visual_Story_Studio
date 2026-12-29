// P0-06-TXT-EDIT-TRIAL. Adjacent line breaks look alike in a textarea.
// Deleting the selected one must leave the other byte-for-byte intact.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

const before = '清晨\r听见潮声。\n𠮷野沿台阶而下。'
const after = '汽笛响了。\r\n风从东来。\n雪停了。\r'
const lf = text => text.replace(/\r\n?/gu, '\n')
const cases = [
  { key: 'Backspace', remove: '\r\n', keep: '\n' },
  { key: 'Delete', remove: '\n', keep: '\r\n' },
  { key: 'Delete', remove: '\n', keep: '\r\n', collapse: 'ArrowLeft' },
  { key: 'Backspace', remove: '\r\n', keep: '\n', collapse: 'ArrowRight', linked: true },
]

await runStudio(async ({ page, request, commands, open }) => {
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const works = []
  for (const { key, remove, keep, collapse } of cases) {
    const reply = await request('import_manuscript', { projectId, request: {
      commandId: randomUUID(), name: '潮声 ' + (collapse ?? '') + key,
      chapters: [{ title: '下山', text: before + remove + keep + after }],
    } })
    assert.equal(reply.error, undefined)
    works.push(reply.value)
  }
  await open()
  await page.setViewportSize({ width: 1580, height: 940 })
  // Supply a synthetic folder and reference text, with the real native comparison.
  await page.evaluate(() => {
    const run = window.testCommand
    window.testCommand = async (name, args) => {
      if (name === 'choose_export_directory')
        return { value: { token: crypto.randomUUID(), path: 'D:\\合成交稿目录' } }
      if (name === 'release_export_directory') return { value: null }
      if (name === 'preview_export' && args.token != null)
        return run('test_verbatim_compare', { request: args.request, token: null, existing: window.referenceText })
      return run(name, args)
    }
  })
  const area = page.locator('[data-kind=script] textarea.prose')
  const modal = page.getByRole('dialog', { name: '导出作品', exact: true })
  const button = name => modal.getByRole('button', { name, exact: true })
  const results = []
  for (const [i, { key, remove, keep, collapse, linked }] of cases.entries()) {
    const work = works[i]
    const expected = before + keep + after
    await page.evaluate(text => { window.referenceText = text }, expected)
    await page.getByLabel('当前作品', { exact: true }).selectOption(work.documentId)
    await page.waitForFunction(id => document.querySelector('textarea.prose')?.dataset.document === id, work.chapters[0].id)
    if (linked) {
      await page.locator('[data-kind=script] .desk-label').click()
      await page.getByRole('menuitem', { name: '左右拆分', exact: true }).click()
      await page.getByRole('button', { name: '联动编辑当前章节', exact: true }).click()
      await page.getByRole('textbox', { name: '联动正文', exact: true }).waitFor()
    }
    await page.getByTestId('open-export').click()
    await modal.getByRole('checkbox', { name: '原样拼接正文' }).check()
    await modal.getByTestId('verbatim-bytes').waitFor()
    await button('选择文件夹').click()
    await button('定位首处差异').click()
    await button('回正文修改').waitFor()
    assert.equal(await modal.getByTestId('export-difference-mark').textContent(), remove)
    await button('回正文修改').click()
    await page.waitForFunction(() => document.activeElement.matches('textarea.prose') && !document.activeElement.readOnly)
    const start = lf(before).length
    assert.deepEqual(await area.evaluate(el => [el.selectionStart, el.selectionEnd]), [start, start + 1])
    if (collapse) await page.keyboard.press(collapse)
    await page.keyboard.press(key)
    assert.equal(await area.inputValue(), lf(expected))

    await page.getByRole('button', { name: '继续核对 TXT', exact: true }).click()
    await modal.getByTestId('verbatim-bytes').waitFor()
    const disk = await request('refresh_project', { projectId })
    assert.equal(disk.error, undefined)
    const saved = disk.value.works.find(item => item.documentId === work.documentId)
    assert.equal(saved.revision, work.revision + 1)
    await button('选择文件夹').click()
    const comparison = modal.locator('.export-comparison:is([data-state=match],[data-state=different])')
    await comparison.waitFor()
    results.push({ key, stored: saved.chapters[0].text, comparison: await comparison.getAttribute('data-state') })
    await button('关闭').click()
    await modal.waitFor({ state: 'hidden' })
    // Undo and redo through the editor, with a real save between them.
    for (const [shortcut, raw] of [['z', before + remove + keep + after], ['y', expected]]) {
      await area.press('Control+' + shortcut)
      assert.equal(await area.inputValue(), lf(raw))
      if (linked) assert.equal(await page.getByRole('textbox', { name: '联动正文', exact: true }).inputValue(), lf(raw))
      await area.press('Control+s')
      await page.locator('.save-state.clean').waitFor()
      const reply = await request('refresh_project', { projectId })
      const fresh = reply.value.works.find(item => item.documentId === work.documentId)
      assert.equal(fresh.chapters[0].text, raw, key + ' then Ctrl+' + shortcut)
    }
  }
  assert.equal(commands.filter(name => name === 'test_verbatim_compare').length, 2 * cases.length)
  assert.ok(!commands.includes('write_export'))
  assert.deepEqual(results, cases.map(({ key, keep }) => ({ key, stored: before + keep + after, comparison: 'match' })))
  console.log('PASS Backspace, Delete, undo and redo preserve mixed line breaks on disk and match the reference TXT')
})
