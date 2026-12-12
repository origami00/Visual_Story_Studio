import assert from 'node:assert/strict'

// Read the blocks referenced by the items. A split also retains historical
// blocks, so a search for a matching string anywhere in the DB is insufficient.
async function snapshot(ctx) {
  return JSON.parse(await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)",
    'assert db.execute("PRAGMA application_id").fetchone()==(0x56535344,)',
    'assert db.execute("PRAGMA integrity_check").fetchone()==("ok",)',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    '(revision,),=db.execute("SELECT revision FROM documents").fetchall()',
    'receipts=db.execute("SELECT count(*) FROM command_receipts").fetchone()[0]',
    'rows=db.execute("""SELECT i.id,s.title,b.content_json,s.sort_order,s.metadata_json,b.id,b.revision',
    '  FROM document_items i JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id',
    '  JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.deleted_at IS NULL',
    '  ORDER BY s.sort_order""").fetchall()',
    'assert len(rows)==db.execute("SELECT count(*) FROM document_sections").fetchone()[0]',
    'assert len(rows)==db.execute("SELECT count(*) FROM document_items").fetchone()[0]',
    'for index,row in enumerate(rows):',
    '    assert row[3]==index and json.loads(row[4])["archived"] is False',
    'chapters=[[i,title,json.loads(body)["text"]] for i,title,body,*_ in rows]',
    'print(json.dumps(dict(revision=revision,receipts=receipts,chapters=chapters,rows=rows)))',
    'db.close()',
  ]))
}

function committedOnce(before, after, chapters) {
  assert.equal(after.revision, before.revision + 1)
  assert.equal(after.receipts, before.receipts + 1)
  assert.deepEqual(after.chapters, chapters)
}

// The split dialog makes the editor inert. Check the underlying DOM without
// dismissing the dialog or moving focus away from the retained form.
async function editor(ctx, chapters, selected, text) {
  const buttons = ctx.page.locator('button[data-chapter-id]')
  assert.deepEqual(await buttons.evaluateAll(items => items.map(item => [
    item.dataset.chapterId, item.getAttribute('aria-label'), item.getAttribute('aria-pressed') === 'true',
  ])), chapters.map(([id, title]) => [id, title, id === selected]))
  assert.equal(await ctx.page.locator('textarea[aria-label="正文"]').inputValue(), text)
}

export async function run(ctx) {
  await ctx.launch()
  await ctx.createProject()
  const first = '第一章'
  const second = '返航'
  const middle = '未寄出的信'
  const left = '　渡口的灯还亮着。🪶\n\n'
  const right = '她把信收回口袋。'
  const revised = left + right
  const original = '　渡口的灯灭了。'
  const other = '下一班船，明天清晨出发。'
  const clean = () => ctx.page.locator('.save-state.clean:enabled').waitFor()
  const selected = title => ctx.page.getByRole('button', { name: title, exact: true, pressed: true }).waitFor()
  const idOf = async title => {
    const id = await ctx.chapter(title).getAttribute('data-chapter-id')
    assert.ok(id)
    return id
  }

  const a = await idOf(first)
  await ctx.draft().fill(original)
  await clean()
  await ctx.button('新建章节').click()
  await ctx.input('章节名称').fill(second)
  await ctx.button('创建章节').click()
  await selected(second)
  const b = await idOf(second)
  assert.notEqual(a, b)
  await ctx.draft().fill(other)
  await clean()
  await ctx.chapter(first).click()
  await selected(first)
  const before = await snapshot(ctx)
  assert.deepEqual(before.chapters, [[a, first, original], [b, second, other]])
  await editor(ctx, before.chapters, a, original)

  await ctx.denyWrites()
  try {
    await ctx.draft().fill(revised)
    assert.match(await ctx.page.locator('.save-state').getAttribute('class'), /\b(dirty|saving)\b/)
    await ctx.chapter(second).click()
    await ctx.page.locator('.save-state.error:enabled').waitFor()
    await editor(ctx, before.chapters, a, revised)
    assert.deepEqual(await snapshot(ctx), before)
    await ctx.nativeControl('close').completed
    const exit = ctx.page.getByRole('dialog', { name: '正文还没有保存', exact: true })
    await exit.waitFor()
    await ctx.snap('chapter-switch-blocked-close')
    await exit.getByRole('button', { name: '继续编辑', exact: true }).click()
    await exit.waitFor({ state: 'hidden' })
    await editor(ctx, before.chapters, a, revised)
    assert.deepEqual(await snapshot(ctx), before)
  } finally {
    await ctx.release()
  }
  await ctx.button('重试').click()
  await clean()
  const saved = await snapshot(ctx)
  committedOnce(before, saved, [[a, first, revised], [b, second, other]])
  assert.deepEqual(saved.rows[1], before.rows[1])
  await editor(ctx, saved.chapters, a, revised)
  await ctx.chapter(second).click()
  await selected(second)
  await editor(ctx, saved.chapters, b, other)
  await ctx.pass('A locked chapter switch and native close retain the source draft. Retry writes it once to the source only')

  await ctx.chapter(first).click()
  await selected(first)
  await editor(ctx, saved.chapters, a, revised)
  await ctx.draft().press('Control+End')
  await ctx.draft().press('Home')
  assert.equal(await ctx.draft().evaluate(field => field.selectionStart), left.length)
  await ctx.button('从光标拆分').click()
  const title = ctx.input('章节名称')
  await title.fill(middle)
  const form = ctx.page.getByRole('dialog').filter({ has: title })
  const submit = form.getByRole('button', { name: '拆分章节', exact: true })
  await ctx.denyWrites()
  try {
    await submit.click()
    await form.getByRole('alert').waitFor()
    assert.equal(await title.inputValue(), middle)
    assert.ok(await submit.isEnabled())
    await editor(ctx, saved.chapters, a, revised)
    assert.deepEqual(await snapshot(ctx), saved)
    await ctx.snap('chapter-split-blocked')
    await ctx.nativeControl('close').completed
    await form.getByRole('alert').filter({hasText:'章名尚未提交'}).waitFor()
    assert.equal(await title.inputValue(), middle)
    assert.equal(await ctx.page.locator('textarea[aria-label="正文"]').inputValue(), revised)
    assert.deepEqual(await snapshot(ctx), saved)
    await ctx.snap('chapter-title-exit-guard')
    await ctx.pass('A second OS close during the failed split cannot discard the unsubmitted title or alter the source text')
  } finally {
    await ctx.release()
  }
  await submit.click()
  await form.waitFor({ state: 'hidden' })
  await selected(middle)
  const c = await idOf(middle)
  const split = await snapshot(ctx)
  committedOnce(saved, split, [[a, first, left], [c, middle, right], [b, second, other]])
  await editor(ctx, split.chapters, c, right)
  await ctx.pass('A locked split keeps order, selection, text and form. The same form retries at the original UTF-16 offset')

  await ctx.closeWindow()
  await ctx.launch()
  await ctx.openProject()
  await selected(middle)
  await editor(ctx, split.chapters, c, right)
  for (const [id, name, text] of [split.chapters[0], split.chapters[2]]) {
    await ctx.chapter(name).click()
    await selected(name)
    await editor(ctx, split.chapters, id, text)
  }
  await ctx.closeWindow()
  assert.deepEqual(await snapshot(ctx), split)
  await ctx.pass('Reopening restores the selected split chapter and all three exact bodies without any extra write')
}
