// P0-06-VERSION-HISTORY / G04: native #77 -> current upgrade, three processes.
// writing-smoke owns the isolated fixture, process lifecycle and failure cleanup.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'

const previousSha256 = 'a662e75f5b45d2169fad2d3eb99679f33f26574aaad88998f6d633589f3b7390'
const sha = async path => createHash('sha256').update(await readFile(path)).digest('hex')

// This reader is deliberately independent of the Tauri history API. Read only
// the new exercise DB, including the exact blocks referenced by each chapter.
export async function readDisk(ctx) {
  return JSON.parse(await ctx.inspectDatabase([
    'import json,pathlib,sqlite3,sys',
    "db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True,timeout=5)",
    'assert db.execute("PRAGMA application_id").fetchone()==(0x56535344,)',
    `assert db.execute("PRAGMA user_version").fetchone()==(${ctx.evidence.mode === "backup" ? 6 : 4},)`,
    'assert db.execute("PRAGMA integrity_check").fetchone()==("ok",)',
    'assert not db.execute("PRAGMA foreign_key_check").fetchall()',
    'docs=db.execute("SELECT id,work_id,revision FROM documents WHERE deleted_at IS NULL ORDER BY id").fetchall()',
    'works=db.execute("SELECT id,name FROM works WHERE deleted_at IS NULL ORDER BY id").fetchall()',
    'chapters=db.execute("""SELECT i.id,i.document_id,i.section_id,s.title,s.sort_order,s.metadata_json,',
    ' b.id,b.revision,b.content_json FROM document_items i',
    ' JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id',
    ' LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id',
    ' WHERE b.deleted_at IS NULL ORDER BY i.document_id,s.sort_order,i.id""").fetchall()',
    'chapters=[dict(id=i,document=d,section=s,title=t or "第一章",position=p,',
    ' archived=False if m is None else json.loads(m)["archived"],block=b,blockRevision=r,text=json.loads(v)["text"])',
    ' for i,d,s,t,p,m,b,r,v in chapters]',
    'receipts=db.execute("""SELECT command_id,command_type,result_json,operation_id,transaction_id',
    ' FROM command_receipts ORDER BY command_id""").fetchall()',
    'receipts=[dict(command=c,kind=k,result=json.loads(v),operation=o,transaction=t) for c,k,v,o,t in receipts]',
    'versions=db.execute("""SELECT id,subject_id,revision_number,operation_summary,snapshot_json,snapshot_hash',
    ' FROM revisions ORDER BY subject_id,revision_number,id""").fetchall()',
    'versions=[dict(id=i,document=d,number=n,summary=json.loads(s) if s else None,',
    ' snapshot=json.loads(v) if v else None,sha256=h) for i,d,n,s,v,h in versions]',
    'print(json.dumps(dict(documents=docs,works=works,chapters=chapters,receipts=receipts,versions=versions)))',
    'db.close()',
  ]))
}

const byChapter = (disk, id) => {
  const chapter = disk.chapters.find(item => item.id === id)
  assert.ok(chapter, 'The selected chapter must still reference a stored body')
  return chapter
}
const docRevision = (disk, document) => {
  const row = disk.documents.find(([id]) => id === document)
  assert.ok(row)
  return row[2]
}
const commands = (disk, kind) => disk.receipts.filter(row => row.kind === kind)
const checkpoints = (disk, category) => disk.versions.filter(row => row.summary?.category === category)

export async function run(ctx, oldExe) {
  assert.equal(await sha(oldExe), previousSha256, 'Use the verified PR #77 chapter executable')
  ctx.evidence.history = { previousSha256, expectedProcesses: 3, diskReads: [] }
  const evidence = ctx.evidence.history
  const first = '第一章'
  const second = '隔岸'
  const anchor = Array.from({ length: 32 }, (_, index) => '守候的第' + (index + 1) + '盏船灯仍在。\n').join('')
  const a = '　潮水退去，栈桥还湿着。🪶\n她把第一封信放进旧口袋。\n门外有人轻敲了两声。\n“明早再来。”\n船灯向北。\n' + anchor
  const b = a.replace('潮水退去', '潮水涨起').replace('两声', '三声')
  const c = b + '天快亮了。\n'
  const latest = c.replace('第一封信', '第二封信') + '𠮷野写下 e\u0301，等她回来。  \n'
  const other = '隔岸的钟声只属于第二章。'
  const named = '交编辑初稿 🪶'
  const note = '核对潮位与敲门次数。\n备注检索码：潮汐-20261213'
  const clean = () => ctx.page.locator('.save-state.clean:enabled').waitFor({ timeout: 45000 })
  const test = id => ctx.page.getByTestId(id)
  const row = id => test('history-row').and(ctx.page.locator('[data-id="' + id + '"]'))
  const disk = async label => {
    const value = await readDisk(ctx)
    evidence.diskReads.push({ label, receipts: value.receipts.length, versions: value.versions.length })
    return value
  }
  async function save(text) {
    await ctx.draft().fill(text)
    await ctx.page.keyboard.press('Control+s')
    await clean()
    assert.equal(await ctx.draft().inputValue(), text)
  }
  async function openHistory() {
    if (!await test('history-pane').isVisible()) await test('open-history').click()
    await test('history-pane').waitFor()
  }
  async function expand() {
    // Do not assume one particular grouping interval or a fixed row count.
    for (let count = 0; count < 32; count++) {
      const closed = test('history-expand').and(ctx.page.locator('[aria-expanded=false]'))
      if (!await closed.count()) return
      await closed.first().click()
    }
    assert.fail('Unexpectedly many history groups in the small synthetic fixture')
  }
  async function preview(id, text) {
    await expand()
    await row(id).click()
    await ctx.page.waitForFunction(expected => document.querySelector('[data-testid=history-preview]')?.textContent === expected, text,
      { timeout: 45000 })
    assert.equal(await test('history-preview').textContent(), text)
  }
  async function compare(left, right, shot) {
    await test('history-compare-open').click()
    const dialog = ctx.page.getByRole('dialog', { name: '版本对比', exact: true })
    const comparison = dialog.getByTestId('history-compare')
    await comparison.and(ctx.page.locator('[aria-busy=false]')).waitFor({ timeout: 60000 })
    for (const [side, text] of [['left', left], ['right', right]]) {
      const pane = dialog.getByTestId('history-compare-' + side)
      await pane.waitFor()
      // Read only original text nodes; margin labels and visible whitespace
      // indicators must not be mistaken for manuscript content.
      const raw=await pane.locator('.hc-text').evaluateAll(nodes=>nodes.map(node=>{
        const copy=node.cloneNode(true)
        copy.querySelectorAll('.hc-gap').forEach(gap=>gap.remove())
        return copy.textContent
      }).join(''))
      assert.equal(raw,text)
      assert.ok(await pane.locator('[data-diff-kind]:not([data-diff-kind=equal])').count() > 0)
      assert.equal(await pane.locator('textarea,input,[contenteditable=true]').count(), 0)
    }
    const status = comparison.getByRole('status')
    const initial = await status.textContent()
    const parts = initial.match(/差异\s+(\d+)\s*\/\s*(\d+)/)
    assert.ok(parts && Number(parts[2]) > 1, 'Fixture must expose multiple navigable differences')
    await ctx.snap(shot+'-first-change')
    await comparison.getByRole('button', { name: '下一处差异', exact: true }).click()
    const next = await status.textContent()
    assert.notEqual(next, initial)
    await comparison.getByRole('button', { name: '上一处差异', exact: true }).click()
    assert.equal(await status.textContent(), initial)
    await dialog.getByTestId('history-compare-left').focus()
    await ctx.page.keyboard.press('F7')
    assert.equal(await status.textContent(), next)
    await ctx.page.keyboard.press('Shift+F7')
    assert.equal(await status.textContent(), initial)
    const sync = comparison.getByRole('button', { name: '同步滚动', exact: true })
    assert.equal(await sync.getAttribute('aria-pressed'), 'true')
    await sync.click()
    assert.equal(await sync.getAttribute('aria-pressed'), 'false')
    await sync.click()
    assert.equal(await sync.getAttribute('aria-pressed'), 'true')
    const leftPane = dialog.getByTestId('history-compare-left')
    assert.equal(await leftPane.evaluate(element => element.scrollHeight > element.clientHeight), true,
      'The comparison fixture must require scrolling')
    await leftPane.hover()
    await ctx.page.mouse.wheel(0, 240)
    await ctx.page.waitForFunction(() => {
      const left = document.querySelector('[data-testid=history-compare-left]')
      const right = document.querySelector('[data-testid=history-compare-right]')
      return left?.scrollTop > 0 && Math.abs(left.scrollTop - right.scrollTop) < 2
    }, undefined, { timeout: 10000 })
    await ctx.snap(shot)
    await dialog.getByTestId('history-cancel').click()
    await dialog.waitFor({ state: 'hidden' })
  }

  await ctx.launch(oldExe)
  await ctx.createProject()
  const chapterId = await ctx.chapter(first).getAttribute('data-chapter-id')
  assert.ok(chapterId)
  await ctx.button('新建章节').click()
  await ctx.input('章节名称').fill(second)
  await ctx.button('创建章节').click()
  await ctx.chapter(second).and(ctx.page.locator('[aria-pressed=true]')).waitFor()
  await save(other)
  await ctx.chapter(first).click()
  const oldIds = []
  for (const text of [a, b, c]) {
    await save(text)
    const state = await disk('legacy-save-' + oldIds.length)
    const chapter = byChapter(state, chapterId)
    assert.equal(chapter.text, text)
    const saved = commands(state, 'chapter.save').filter(item => item.result.chapter_id === chapterId)
      .sort((x, y) => x.result.revision - y.result.revision).at(-1)
    assert.ok(saved)
    oldIds.push('op:' + saved.operation)
  }
  await ctx.snap('history-01-legacy-chapters')
  await ctx.closeWindow()
  const legacy = await disk('legacy-closed')
  const legacyHash = await sha(ctx.database)
  const document = byChapter(legacy, chapterId).document
  const otherChapter = legacy.chapters.find(item => item.id !== chapterId)
  assert.ok(otherChapter && otherChapter.text === other)
  evidence.legacyOperationIds = oldIds
  await ctx.pass('Verified #77 binary creates two isolated chapters and three saved UTF-8 draft states before native close')

  await ctx.launch()
  await ctx.openProject()
  assert.equal(await ctx.draft().inputValue(), c)
  assert.equal(await sha(ctx.database), legacyHash, 'Opening the older project must not rewrite its database')
  await openHistory()
  for (const [id, text] of [[oldIds[0], a], [oldIds[1], b], [oldIds[2], c]]) await preview(id, text)
  await preview(oldIds[0], a)
  const article = test('history-preview')
  assert.equal(await article.getAttribute('contenteditable'), null)
  await article.click()
  assert.equal(await article.evaluate(el=>el===document.activeElement && !el.isContentEditable),true)
  // Raw IME injection can target the last editable search field even when a
  // read-only element is focused. Use real key events against the reader.
  await ctx.page.keyboard.type('readonly')
  assert.equal(await test('history-search').inputValue(),'')
  assert.equal(await article.textContent(), a)
  assert.equal(await ctx.draft().inputValue(), c)
  assert.deepEqual(await disk('legacy-preview-readonly'), legacy)
  await ctx.snap('history-02-legacy-delta-readonly')
  await ctx.pass('The current executable previews all three older edit deltas, including an expanded group, without changing editor or disk')

  await test('history-name').click()
  const nameDialog = ctx.page.getByRole('dialog', { name: '创建命名版本', exact: true })
  assert.equal(await nameDialog.getByTestId('history-confirm').isDisabled(), true)
  await nameDialog.getByTestId('name-input').fill(named)
  await nameDialog.getByTestId('note-input').fill(note)
  await ctx.snap('history-03-name-note')
  await nameDialog.getByTestId('history-confirm').click()
  await nameDialog.waitFor({ state: 'hidden' })
  const namedDisk = await disk('named-version')
  assert.equal(docRevision(namedDisk, document), docRevision(legacy, document))
  assert.equal(commands(namedDisk, 'history.name').length, commands(legacy, 'history.name').length + 1)
  const namedVersion = checkpoints(namedDisk, 'manual').find(item => item.summary.name === named)
  assert.ok(namedVersion)
  assert.equal(namedVersion.summary.note, note)
  assert.equal(namedVersion.snapshot.targetBody.text, c)
  await test('history-filter').selectOption('manual')
  await row(namedVersion.id).waitFor()
  assert.deepEqual(await test('history-row').evaluateAll(items => items.map(item => item.dataset.id)), [namedVersion.id])
  await test('history-search').fill('潮汐-20261213')
  await row(namedVersion.id).waitFor()
  await test('history-search').fill('没有这个版本-合成断言')
  await ctx.page.getByRole('status').filter({ hasText: '没有匹配的版本' }).waitFor()
  assert.equal(await test('history-row').count(), 0)
  await test('history-search').fill('')
  await test('history-filter').selectOption('automatic')
  await expand()
  await row(oldIds[0]).waitFor()
  assert.ok((await test('history-row').evaluateAll(items => items.map(item => item.dataset.kind))).every(kind => kind === 'automatic'))
  await test('history-filter').selectOption('all')
  await ctx.pass('A named immutable checkpoint stores its note without changing the draft revision; type and note searches filter visible history')

  await save(latest)
  const beforeRestore = await disk('current-before-compare')
  await preview(oldIds[0], a)
  await test('history-target').selectOption('')
  await compare(a, latest, 'history-04-old-versus-current')
  assert.equal(await ctx.draft().inputValue(), latest)
  await test('history-target').selectOption(oldIds[1])
  await compare(a, b, 'history-05-two-old-versions')
  assert.equal(await ctx.draft().inputValue(), latest)
  assert.deepEqual(await disk('comparison-readonly'), beforeRestore)
  await ctx.pass('Old/current and two-old-version comparisons preserve exact text on both sides and support buttons, F7, Shift+F7 and synchronized wheel scrolling')

  await test('history-restore').click()
  let restore = ctx.page.getByRole('dialog', { name: '恢复历史版本', exact: true })
  await restore.getByTestId('history-cancel').click()
  await restore.waitFor({ state: 'hidden' })
  assert.equal(await ctx.draft().inputValue(), latest)
  assert.deepEqual(await disk('cancelled-restore'), beforeRestore)
  await test('history-restore').click()
  restore = ctx.page.getByRole('dialog', { name: '恢复历史版本', exact: true })
  await ctx.denyWrites()
  try {
    await restore.getByTestId('history-confirm').click()
    await restore.getByRole('alert').waitFor({ timeout: 45000 })
    assert.equal(await restore.getByTestId('history-confirm').isEnabled(), true)
    assert.equal(await ctx.draft().inputValue(), latest)
    assert.deepEqual(await disk('locked-restore'), beforeRestore)
    await ctx.snap('history-06-restore-write-locked')
  } finally {
    await ctx.release()
  }
  await restore.getByTestId('history-confirm').click()
  await restore.waitFor({ state: 'hidden' })
  await clean()
  assert.equal(await ctx.draft().inputValue(), a)
  const restored = await disk('restore-retried-once')
  assert.equal(docRevision(restored, document), docRevision(beforeRestore, document) + 1)
  assert.equal(commands(restored, 'history.restore').length, commands(beforeRestore, 'history.restore').length + 1)
  assert.equal(restored.receipts.length, beforeRestore.receipts.length + 1)
  assert.equal(restored.versions.length, beforeRestore.versions.length + 2)
  const pre = checkpoints(restored, 'pre_restore').filter(item => !beforeRestore.versions.some(old => old.id === item.id))
  const post = checkpoints(restored, 'post_restore').filter(item => !beforeRestore.versions.some(old => old.id === item.id))
  assert.equal(pre.length, 1)
  assert.equal(post.length, 1)
  assert.equal(pre[0].snapshot.targetBody.text, latest)
  assert.equal(post[0].snapshot.targetBody.text, a)
  assert.equal(byChapter(restored, chapterId).text, a)
  assert.deepEqual(byChapter(restored, otherChapter.id), otherChapter)
  await test('history-filter').selectOption('restore')
  await row(pre[0].id).waitFor()
  await row(post[0].id).waitFor()
  assert.deepEqual((await test('history-row').evaluateAll(items => items.map(item => item.dataset.kind))).sort(), ['post_restore', 'pre_restore'])
  await ctx.snap('history-07-restored-records')
  await ctx.pass('Cancel and a real SQLite write lock leave the draft unchanged; the retained form retries as one restore receipt and exactly one before/after pair')

  const continued = a + '恢复后，她终于提笔。\n'
  await save(continued)
  const finished = await disk('continued-after-restore')
  assert.equal(docRevision(finished, document), docRevision(restored, document) + 1)
  assert.equal(byChapter(finished, chapterId).text, continued)
  assert.deepEqual(byChapter(finished, otherChapter.id), otherChapter)
  await ctx.closeWindow()
  const closed = await disk('current-closed')
  await ctx.launch()
  await ctx.openProject()
  assert.equal(await ctx.draft().inputValue(), continued)
  await openHistory()
  await test('history-filter').selectOption('all')
  await preview(namedVersion.id, c)
  await preview(pre[0].id, latest)
  await preview(post[0].id, a)
  await preview(oldIds[0], a)
  await ctx.snap('history-08-reopened-history')
  assert.deepEqual(await disk('reopened-history-readonly'), closed)
  await ctx.closeWindow()
  assert.deepEqual(await disk('final-integrity'), closed)
  evidence.restoredVersionIds = [pre[0].id, post[0].id]
  evidence.namedVersionId = namedVersion.id
  await ctx.pass('A third native process retains the continued draft, named checkpoint, old deltas and both restore records with SQLite integrity and foreign keys intact')
}
