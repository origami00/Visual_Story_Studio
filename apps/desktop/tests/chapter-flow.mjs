import { desktopSchema } from './development-lineage.mjs'
import assert from 'node:assert/strict'

// Verify the item IDs from the actual chapter buttons against the independently
// stored order and UTF-8 bytes, including chapters hidden in the recycle bin.
async function checkDisk(ctx, order, archived = []) {
  const result = await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)",
    'assert db.execute("PRAGMA application_id").fetchone()==(0x56535344,)',
    `assert db.execute("PRAGMA user_version").fetchone()==(${desktopSchema},)`,
    'assert db.execute("PRAGMA integrity_check").fetchone()==("ok",)',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'rows=db.execute("""SELECT i.id,s.title,s.sort_order,s.metadata_json,b.content_json',
    '  FROM document_sections s',
    '  JOIN document_items i ON i.section_id=s.id AND i.document_id=s.document_id',
    '  JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id',
    '  WHERE b.deleted_at IS NULL ORDER BY s.sort_order""")',
    'print(json.dumps([[item,title,pos,json.loads(meta),json.loads(body)["text"].encode("utf-8").hex()]',
    '  for item,title,pos,meta,body in rows]))',
    'db.close()',
  ])
  assert.deepEqual(JSON.parse(result), order.map((chapter, index) => [
    chapter.id, chapter.title, index, { vssChapter: 1, archived: archived.includes(chapter) },
    Buffer.from(chapter.text, 'utf8').toString('hex'),
  ]))
}

export async function run(ctx) {
  // Each launch has a new WebView. Resolve all locators against the live page.
  const item = name => ctx.page.getByRole('menuitem', { name, exact: true })
  async function readChapter(title) {
    const id = await ctx.chapter(title).getAttribute('data-chapter-id')
    assert.ok(id, 'Missing item ID for ' + title)
    return { id, title, text: '' }
  }
  async function current(selected, order) {
    const rows = ctx.page.locator('button[data-chapter-id]')
    await rows.nth(order.indexOf(selected)).and(ctx.chapter(selected.title))
      .and(ctx.page.locator('[aria-pressed=true]')).waitFor()
    await ctx.page.waitForFunction(() =>
      document.activeElement?.getAttribute('aria-label') === '正文' && !document.activeElement.readOnly)
    assert.equal(await ctx.draft().inputValue(), selected.text)
    assert.deepEqual(await rows.evaluateAll(buttons => buttons.map(button => [
      button.dataset.chapterId, button.getAttribute('aria-label'), button.getAttribute('aria-pressed'),
    ])), order.map(chapter => [chapter.id, chapter.title, String(chapter === selected)]))
  }
  async function menu(chapter, action) {
    await ctx.chapterMenu(chapter.title)
    await item(action).click()
  }
  async function confirm(action, title) {
    const dialog = ctx.page.getByRole('dialog')
    if (title !== undefined) await ctx.input('章节名称').fill(title)
    await dialog.getByRole('button', { name: action, exact: true }).click()
    await dialog.waitFor({ state: 'hidden' })
  }
  async function restore(chapter) {
    await ctx.button('回收站').click()
    await ctx.button('恢复 ' + chapter.title).click()
    await confirm('恢复章节')
  }

  await ctx.launch()
  await ctx.createProject()
  const first = await readChapter('第一章')
  await current(first, [first])
  first.text = '　潮水刚退。\n\n沙上还有一行脚印。  '
  await ctx.draft().fill(first.text)
  await ctx.button('新建章节').click()
  await confirm('创建章节', '雾里')
  const second = await readChapter('雾里')
  await current(second, [first, second])

  // Switch while the draft is still pending. Check storage before any other
  // command, idle-save wait, or shutdown can mask a missed flush.
  second.text = '𠮷野把纸船放回水里。\n船尾写着 e\u0301。\n'
  await ctx.draft().fill(second.text)
  assert.match(await ctx.button('立即保存').getAttribute('class'), /\b(dirty|saving)\b/)
  await ctx.chapter(first.title).click()
  await current(first, [first, second])
  await checkDisk(ctx, [first, second])
  await ctx.pass('Creating a chapter and switching with pending edits preserve two independent drafts on disk')

  await ctx.chapter(second.title).click()
  await current(second, [first, second])
  await menu(second, '重命名')
  assert.equal(await ctx.input('章节名称').inputValue(), second.title)
  second.title = '雾里的纸船'
  await confirm('保存名称', second.title)
  await current(second, [first, second])
  await ctx.chapter(first.title).click()
  await current(first, [first, second])
  await ctx.page.keyboard.press('Control+Shift+n')
  await confirm('创建章节', '渡口')
  const third = await readChapter('渡口')
  await current(third, [first, third, second])
  third.text = '🪶 这是谁的信？\n\n“留给明天。”　'
  await ctx.draft().fill(third.text)
  await ctx.chapter(second.title).click()
  await current(second, [first, third, second])
  await menu(second, '上移')
  await current(second, [first, second, third])
  await ctx.chapter(first.title).click()
  await current(first, [first, second, third])
  await menu(first, '下移')
  const order = [second, first, third]
  await current(first, order)
  await checkDisk(ctx, order)
  await ctx.snap('01-reordered')
  await ctx.pass('Rename, insert after the selected chapter, move up and move down preserve IDs and UTF-8 bodies')

  await menu(first, '移入回收站')
  await confirm('移入回收站')
  await current(third, [second, third])
  await menu(third, '移入回收站')
  await confirm('移入回收站')
  await current(second, [second])
  await ctx.chapterMenu(second.title)
  assert.equal(await item('移入回收站').isDisabled(), true)
  await ctx.page.keyboard.press('Escape')
  await ctx.closeWindow()
  await checkDisk(ctx, order, [first, third])
  await ctx.pass('Archiving selects the next or previous chapter and protects the last active chapter')

  await ctx.launch()
  await ctx.openProject()
  await current(second, [second])
  await restore(third)
  await current(third, [second, third])
  await restore(first)
  await current(first, order)
  await ctx.snap('02-restored')
  await ctx.pass('Archived chapters survive restart and restore in reverse order to their original positions')

  // Reopen on neither the first row nor the most recently restored chapter.
  await ctx.chapter(third.title).click()
  await current(third, order)
  await ctx.closeWindow()
  await checkDisk(ctx, order)
  await ctx.launch()
  await ctx.openProject()
  await current(third, order)
  await ctx.snap('03-reopened')
  for (const chapter of [first, second]) {
    await ctx.chapter(chapter.title).click()
    await current(chapter, order)
  }
  await ctx.closeWindow()
  await checkDisk(ctx, order)
  await ctx.pass('A fresh process restores the selected chapter and editor focus with every title, ID, position and byte intact')
}
