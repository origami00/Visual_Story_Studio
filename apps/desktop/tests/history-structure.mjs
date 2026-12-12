// P0-06-VERSION-HISTORY / G04: structural compensation and history ownership.
// Two current native processes; all data comes from writing-smoke's new project.
import assert from 'node:assert/strict'
import { readDisk } from './history-flow.mjs'

const semantic = (disk, document) => disk.chapters.filter(item => item.document === document)
  .map(({ id, title, position, archived, text }) => ({ id, title, position, archived, text }))
const revision = (disk, document) => disk.documents.find(([id]) => id === document)[2]
const count = (disk, kind) => disk.receipts.filter(item => item.kind === kind).length

export async function run(ctx) {
  ctx.evidence.historyStructure = { expectedProcesses: 2, compensation: [] }
  const evidence = ctx.evidence.historyStructure
  const test = id => ctx.page.getByTestId(id)
  const clean = () => ctx.page.locator('.save-state.clean:enabled').waitFor({ timeout: 45000 })
  const dialog = () => ctx.page.getByRole('dialog').filter({ has: test('structure-confirm') })
  const menu = async (title, action) => {
    await ctx.chapterMenu(title)
    await ctx.page.getByRole('menuitem', { name: action, exact: true }).click()
  }
  async function confirm(action, title) {
    const modal = ctx.page.getByRole('dialog').filter({ has: ctx.page.getByRole('button', { name: action, exact: true }) })
    if (title !== undefined) await modal.getByRole('textbox', { name: '章节名称', exact: true }).fill(title)
    await modal.getByRole('button', { name: action, exact: true }).click()
    await modal.waitFor({ state: 'hidden' })
  }
  async function save(text) {
    await ctx.draft().fill(text)
    await ctx.page.keyboard.press('Control+s')
    await clean()
  }
  async function openHistory() {
    if (!await test('history-pane').isVisible()) await test('open-history').click()
    await test('history-pane').waitFor()
  }
  async function order(ids) {
    await ctx.page.waitForFunction(expected => JSON.stringify(
      [...document.querySelectorAll('button[data-chapter-id]')].map(item => item.dataset.chapterId)) === JSON.stringify(expected),
    ids, { timeout: 45000 })
  }
  async function selectedDisk(disk, document) {
    const pressed = ctx.page.locator('button[data-chapter-id][aria-pressed=true]')
    await pressed.waitFor()
    const id = await pressed.getAttribute('data-chapter-id')
    const chapter = disk.chapters.find(item => item.id === id)
    assert.ok(chapter && chapter.document === document && !chapter.archived)
    assert.equal(await ctx.draft().inputValue(), chapter.text)
    assert.deepEqual(await ctx.page.locator('button[data-chapter-id]').evaluateAll(items => items.map(item => item.dataset.chapterId)),
      disk.chapters.filter(item => item.document === document && !item.archived).map(item => item.id))
  }
  async function compensate(before, expected, document, kind) {
    const control = test('structure-undo')
    await control.waitFor()
    assert.equal(await control.isEnabled(), true)
    await control.click()
    const modal = dialog()
    await modal.waitFor()
    await modal.getByTestId('structure-confirm').click()
    await modal.waitFor({ state: 'hidden' })
    const after = await readDisk(ctx)
    assert.equal(revision(after, document), revision(before, document) + 1)
    assert.equal(after.receipts.length, before.receipts.length + 1)
    assert.equal(count(after, kind), count(before, kind) + 1)
    assert.deepEqual(semantic(after, document), expected)
    for (const [other] of before.documents) {
      if (other === document) continue
      assert.deepEqual(after.documents.find(([id]) => id === other), before.documents.find(([id]) => id === other))
      assert.deepEqual(semantic(after, other), semantic(before, other))
    }
    await selectedDisk(after, document)
    return after
  }
  async function roundTrip(before, changed, document, label, expectedUndo = semantic(before, document)) {
    const undone = await compensate(changed, expectedUndo, document, 'chapter.undo')
    const redone = await compensate(undone, semantic(changed, document), document, 'chapter.redo')
    evidence.compensation.push({ label, document, before: revision(before, document),
      changed: revision(changed, document), undone: revision(undone, document), redone: revision(redone, document) })
    return redone
  }
  async function nameVersion(name, note) {
    await test('history-name').click()
    const modal = ctx.page.getByRole('dialog', { name: '创建命名版本', exact: true })
    await modal.getByTestId('name-input').fill(name)
    await modal.getByTestId('note-input').fill(note)
    await modal.getByTestId('history-confirm').click()
    await modal.waitFor({ state: 'hidden' })
    const state = await readDisk(ctx)
    const version = state.versions.find(item => item.summary?.name === name)
    assert.ok(version)
    return version
  }
  async function namedOnly(version, text) {
    await test('history-filter').selectOption('manual')
    const chosen = test('history-row').and(ctx.page.locator('[data-id="' + version.id + '"]'))
    await chosen.click()
    await ctx.page.waitForFunction(expected => document.querySelector('[data-testid=history-preview]')?.textContent === expected,
      text, { timeout: 45000 })
    assert.deepEqual(await test('history-row').evaluateAll(items => items.map(item => item.dataset.id)), [version.id])
    assert.equal(await test('history-preview').textContent(), text)
  }

  await ctx.launch()
  await ctx.createProject()
  const initial = '第一章'
  const renamed = '潮汐初章'
  const second = '灯塔'
  const splitTitle = '未寄出的信'
  const left = '　潮声把她叫醒。🪶\n\n'
  const right = '𠮷野收起 e\u0301 写成的船票。\n'
  const body = left + right
  const secondBody = '灯塔亮起，第二章独有的句子。\n'
  await save(body)
  const firstId = await ctx.chapter(initial).getAttribute('data-chapter-id')
  assert.ok(firstId)
  let before = await readDisk(ctx)
  const document = before.chapters.find(item => item.id === firstId).document
  const work = before.documents.find(([id]) => id === document)[1]

  await ctx.button('新建章节').click()
  await confirm('创建章节', second)
  const secondId = await ctx.chapter(second).getAttribute('data-chapter-id')
  let changed = await readDisk(ctx)
  const created = changed.chapters.find(item => item.id === secondId)
  assert.ok(created && created.text === '' && !created.archived)
  // Undo retains the new empty chapter in the recycle bin instead of deleting
  // its identity. Redo must reactivate that same chapter, not create another.
  const undoCreate = [...semantic(before, document).map(item => ({ ...item, position: item.position ?? 0 })),
    { id: secondId, title: second, position: 1, archived: true, text: '' }]
  await roundTrip(before, changed, document, 'create', undoCreate)
  assert.equal(await ctx.chapter(second).getAttribute('data-chapter-id'), secondId)
  await save(secondBody)
  await ctx.chapter(initial).click()
  before = await readDisk(ctx)
  await menu(initial, '重命名')
  await confirm('保存名称', renamed)
  changed = await readDisk(ctx)
  await roundTrip(before, changed, document, 'rename')
  assert.equal(await ctx.chapter(renamed).getAttribute('data-chapter-id'), firstId)

  before = await readDisk(ctx)
  await menu(renamed, '下移')
  await order([secondId, firstId])
  changed = await readDisk(ctx)
  await roundTrip(before, changed, document, 'move')
  // Put the first chapter before the second before the split/merge exercise.
  await menu(renamed, '上移')
  await order([firstId, secondId])
  await ctx.chapter(renamed).click()
  before = await readDisk(ctx)
  await ctx.draft().press('Control+End')
  await ctx.draft().press('Home')
  // A trailing LF puts Home on the empty final line. Go to the preceding line
  // so the UTF-16 selection is the beginning of the intended right half.
  await ctx.draft().press('ArrowUp')
  await ctx.draft().press('Home')
  assert.equal(await ctx.draft().evaluate(field => field.selectionStart), left.length)
  await ctx.button('从光标拆分').click()
  await confirm('拆分章节', splitTitle)
  changed = await readDisk(ctx)
  const splitId = await ctx.chapter(splitTitle).getAttribute('data-chapter-id')
  assert.ok(splitId)
  assert.equal(changed.chapters.find(item => item.id === firstId).text, left)
  assert.equal(changed.chapters.find(item => item.id === splitId).text, right)
  const undoSplit = semantic(changed, document).map(item => item.id === firstId ? { ...item, text: body } :
    item.id === splitId ? { ...item, archived: true } : item)
  await roundTrip(before, changed, document, 'split', undoSplit)
  before = await readDisk(ctx)
  await menu(splitTitle, '合并到上一章')
  await confirm('合并章节')
  changed = await readDisk(ctx)
  assert.equal(changed.chapters.find(item => item.id === firstId).text, body)
  assert.equal(changed.chapters.find(item => item.id === splitId).archived, true)
  await roundTrip(before, changed, document, 'merge')
  await ctx.snap('history-structure-01-split-merge-compensation')
  await ctx.pass('Create, rename, move, split and merge each undo and redo through append-only commands, preserving chapter IDs and exact UTF-8 bodies')

  before = await readDisk(ctx)
  await menu(second, '移入回收站')
  await confirm('移入回收站')
  changed = await readDisk(ctx)
  await roundTrip(before, changed, document, 'archive')
  before = await readDisk(ctx)
  await ctx.button('回收站').click()
  await ctx.button('恢复 ' + second).click()
  await confirm('恢复章节')
  changed = await readDisk(ctx)
  await roundTrip(before, changed, document, 'restore')
  await ctx.chapter(renamed).click()
  const cancelBefore = await readDisk(ctx)
  await test('structure-undo').click()
  const cancelDialog = dialog()
  await cancelDialog.getByRole('button', { name: '取消', exact: true }).click()
  await cancelDialog.waitFor({ state: 'hidden' })
  assert.deepEqual(await readDisk(ctx), cancelBefore)
  await ctx.pass('Archive and restore compensate in both directions; cancelling the structure confirmation causes no project write')

  await openHistory()
  const firstVersion = await nameVersion('潮声独有版本', '只属于潮声初章')
  await ctx.chapter(second).click()
  const secondVersion = await nameVersion('灯塔独有版本', '只属于第二章')
  await ctx.page.keyboard.press('Control+n')
  await ctx.input('作品名称').fill('异岸')
  await ctx.button('创建作品').click()
  await ctx.draft().waitFor()
  const otherBody = '另一部作品的第一章。\n不得串入潮声的历史。'
  await save(otherBody)
  const otherId = await ctx.chapter(initial).getAttribute('data-chapter-id')
  const otherDisk = await readDisk(ctx)
  const otherDocument = otherDisk.chapters.find(item => item.id === otherId).document
  const otherWork = otherDisk.documents.find(([id]) => id === otherDocument)[1]
  assert.notEqual(document, otherDocument)
  await openHistory()
  const otherVersion = await nameVersion('异岸独有版本', '只属于异岸')
  await namedOnly(otherVersion, otherBody)
  const scopedBefore = await readDisk(ctx)

  // Browse another work while continuing to edit 异岸. Browsing must neither
  // switch the editor nor grant restore/name permissions to the pinned scope.
  await test('history-work').selectOption(work)
  await test('history-chapter').selectOption(firstId)
  await namedOnly(firstVersion, body)
  assert.equal(await test('history-follow').isChecked(), false)
  assert.equal(await test('history-name').isDisabled(), true)
  assert.equal(await test('history-restore').isDisabled(), true)
  assert.equal(await ctx.draft().inputValue(), otherBody)
  assert.deepEqual(await test('history-chapter').locator('option').evaluateAll(items => items.map(item => item.value)),
    scopedBefore.chapters.filter(item => item.document === document).map(item => item.id))
  await test('history-chapter').selectOption(secondId)
  await namedOnly(secondVersion, secondBody)
  assert.equal(await test('history-restore').isDisabled(), true)
  await test('history-chapter').selectOption(splitId)
  await ctx.page.getByText('已归档 · 只读', { exact: true }).waitFor()
  assert.equal(await test('history-name').isDisabled(), true)
  await test('history-follow').check()
  assert.equal(await test('history-work').inputValue(), otherWork)
  assert.equal(await test('history-chapter').inputValue(), otherId)
  await namedOnly(otherVersion, otherBody)
  assert.equal(await test('history-name').isEnabled(), true)
  assert.deepEqual(await readDisk(ctx), scopedBefore)
  await ctx.snap('history-structure-02-cross-work-scopes')
  await ctx.pass('History selectors isolate chapter and work IDs, keep the active editor fixed while pinned, disable writes to other/archived chapters, and follow back to the current scope')

  await ctx.closeWindow()
  const closed = await readDisk(ctx)
  await ctx.launch()
  await ctx.openProject()
  assert.equal(await ctx.draft().inputValue(), otherBody)
  await openHistory()
  await namedOnly(otherVersion, otherBody)
  await test('history-work').selectOption(work)
  await test('history-chapter').selectOption(firstId)
  await namedOnly(firstVersion, body)
  await test('history-chapter').selectOption(secondId)
  await namedOnly(secondVersion, secondBody)
  assert.deepEqual(await readDisk(ctx), closed)
  await ctx.snap('history-structure-03-reopened-ownership')
  await ctx.closeWindow()
  assert.deepEqual(await readDisk(ctx), closed)
  evidence.workIds = [work, otherWork]
  evidence.chapterIds = [firstId, secondId, splitId, otherId]
  await ctx.pass('After a second native launch, all structural history, named versions and two independent work bodies retain their ownership and pass read-only SQLite integrity checks')
}
