import { desktopSchema } from './development-lineage.mjs'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { lstat, readFile, readdir, realpath } from 'node:fs/promises'
import { join } from 'node:path'

const digest = text => createHash('sha256').update(text, 'utf8').digest('hex')

// Use an independent, read-only SQLite connection to the harness fixture.
async function readDisk(ctx) {
  return JSON.parse(await ctx.inspectDatabase([`
import hashlib, json, pathlib, sqlite3, sys

db = sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri() + '?mode=ro', uri=True, timeout=5)
db.row_factory = sqlite3.Row
db.execute("BEGIN")
assert tuple(db.execute("PRAGMA application_id").fetchone()) == (0x56535344,)
assert tuple(db.execute("PRAGMA user_version").fetchone()) == (${desktopSchema},)
assert tuple(db.execute("PRAGMA integrity_check").fetchone()) == ("ok",)
assert not db.execute("PRAGMA foreign_key_check").fetchall()

chapter, = map(dict, db.execute("""
    SELECT p.id AS project, w.id AS work, w.name AS work_title,
           d.id AS document, d.revision, i.id AS id, s.title AS title,
           b.id AS block, b.revision AS block_revision, b.content_json
    FROM projects p
    JOIN works w ON w.project_id=p.id AND w.deleted_at IS NULL
    JOIN documents d ON d.work_id=w.id AND d.deleted_at IS NULL
    JOIN document_items i ON i.document_id=d.id
    LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=d.id
    JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=d.id
    WHERE p.deleted_at IS NULL AND b.deleted_at IS NULL
"""))
chapter["text"] = json.loads(chapter.pop("content_json"))["text"]

checkpoints = []
for row in db.execute("""
    SELECT c.id, c.status, c.environment_id, c.project_id, c.entity_id,
           c.base_revision, c.buffer_json, c.buffer_hash, c.idempotency_key,
           c.recovery_transaction_id, c.consumed_at, c.created_at, c.updated_at,
           s.status AS session_status
    FROM save_checkpoints c
    JOIN edit_sessions s ON s.id=c.session_id AND s.project_id=c.project_id
      AND s.environment_id=c.environment_id AND s.document_id=c.entity_id
    ORDER BY c.id
"""):
    checkpoint = dict(row)
    raw = checkpoint.pop("buffer_json")
    assert hashlib.sha256(raw.encode("utf-8")).hexdigest() == checkpoint["buffer_hash"]
    checkpoint["buffer"] = json.loads(raw)
    checkpoints.append(checkpoint)
assert len(checkpoints) == db.execute("SELECT count(*) FROM save_checkpoints").fetchone()[0]

receipts = list(map(dict, db.execute("""
    SELECT command_id AS id, command_type AS kind, transaction_id AS txn
    FROM command_receipts ORDER BY command_id
""")))
revisions = list(map(dict, db.execute("""
    SELECT id, transaction_id AS txn, revision_kind AS kind,
           json_extract(snapshot_json, '$.targetBody.chapterId') AS chapter,
           json_extract(snapshot_json, '$.targetBody.text') AS text
    FROM revisions
    WHERE json_extract(snapshot_json, '$.schema')='vss.chapter_snapshot.v1'
    ORDER BY revision_number
""")))
print(json.dumps(dict(chapter=chapter, checkpoints=checkpoints, receipts=receipts, revisions=revisions)))
db.close()
`]))
}

const available = state => state.checkpoints.filter(item => item.status === 'available')

function addedReceipts(before, after) {
  const known = new Set(before.receipts.map(item => item.id))
  assert.deepEqual(after.receipts.filter(item => known.has(item.id)), before.receipts)
  return after.receipts.filter(item => !known.has(item.id))
}

function checkBodyWrite(before, after, text) {
  assert.deepEqual(after.chapter, {
    ...before.chapter,
    text,
    revision: before.chapter.revision + 1,
    block_revision: before.chapter.block_revision + 1,
  })
}

function checkResolution(before, after, draft, choice) {
  const writes = addedReceipts(before, after)
  assert.deepEqual(writes.map(item => item.kind), ['draft.' + choice])
  const resolved = after.checkpoints.find(item => item.id === draft.id)
  assert.ok(resolved)
  assert.ok(resolved.updated_at >= draft.updated_at)
  const recovered = choice === 'recover'
  if (recovered) {
    assert.ok(resolved.consumed_at >= draft.updated_at)
    checkBodyWrite(before, after, draft.buffer.text)
    assert.deepEqual(after.revisions.slice(0, before.revisions.length), before.revisions)
    assert.deepEqual(after.revisions.slice(before.revisions.length)
      .map(item => [item.kind, item.txn, item.chapter, item.text]), [
      ['pre_restore', writes[0].txn, before.chapter.id, before.chapter.text],
      ['post_restore', writes[0].txn, before.chapter.id, draft.buffer.text],
    ])
  } else {
    assert.equal(resolved.consumed_at, null)
    assert.deepEqual(after.chapter, before.chapter)
    assert.deepEqual(after.revisions, before.revisions)
  }
  assert.deepEqual(resolved, {
    ...draft,
    status: recovered ? 'consumed' : 'discarded',
    idempotency_key: null,
    recovery_transaction_id: recovered ? writes[0].txn : null,
    consumed_at: resolved.consumed_at,
    updated_at: resolved.updated_at,
  })
  assert.deepEqual(after.checkpoints.filter(item => item.id !== draft.id),
    before.checkpoints.filter(item => item.id !== draft.id))
  assert.deepEqual(available(after), [])
}

export async function run(ctx) {
  const libraryOpen = () => ctx.page.getByRole('button', { name: /^打开项目/ })
  const openFixture = () => ctx.folderDialog(libraryOpen(), '打开 vss 项目文件夹', ctx.location)
  const dialog = () => ctx.page.getByTestId('recovery-dialog')
  const control = id => dialog().getByTestId('recovery-' + id)
  const clean = () => ctx.page.locator('.save-state.clean:enabled').waitFor()
  const exportTitle = '选择正文副本保存位置'
  const samples = []
  ctx.evidence.recoveryCheckpoints = samples

  async function editor(state) {
    await clean()
    await ctx.page.waitForFunction(({ id, text }) => {
      const area = document.querySelector('textarea[aria-label="正文"]')
      return area?.dataset.document === id && area.value === text &&
        !area.readOnly && !document.querySelector('dialog[data-testid="recovery-dialog"][open]')
    }, state.chapter)
    assert.equal(await ctx.draft().inputValue(), state.chapter.text)
    assert.equal(await dialog().count(), 0)
  }

  async function openComparison(state, draft) {
    await dialog().waitFor()
    const compare = dialog().getByTestId('history-compare')
    await compare.and(ctx.page.locator('[aria-busy="false"]')).waitFor()
    await compare.locator('[data-diff-kind]:not([data-diff-kind="equal"])').first().waitFor()
    const details = await dialog().locator('dd').allTextContents()
    assert.deepEqual(details.slice(0, 2), [state.chapter.work_title, state.chapter.title ?? '第一章'])
    assert.ok(details[2]?.trim())
    assert.equal(details[3], '草稿基线 ' + draft.base_revision + ' · 当前磁盘 ' + state.chapter.revision)
    for (const [side, expected] of [['left', state.chapter.text], ['right', draft.buffer.text]]) {
      const visibleHeight = await compare.getByTestId('history-compare-' + side).evaluate(pane => {
        const a = pane.getBoundingClientRect()
        const b = pane.closest('.recovery-body').getBoundingClientRect()
        return Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top)
      })
      assert.ok(visibleHeight >= 100, 'Recovery text must be visible without scrolling the outer dialog')
      const text = await compare.getByTestId('history-compare-' + side).locator('.hc-text').evaluateAll(rows =>
        rows.map(row => {
          const copy = row.cloneNode(true)
          copy.querySelectorAll('.hc-gap').forEach(gap => gap.remove())
          return copy.textContent
        }).join(''))
      assert.equal(text, expected, side + ' comparison bytes')
    }
  }

  async function crashAfterCheckpoint(label, before, suffix) {
    const text = before.chapter.text + suffix
    assert.deepEqual(available(before), [])
    await ctx.draft().focus()
    await ctx.page.keyboard.press('Control+End')
    const inputAt = performance.now()
    await ctx.page.keyboard.insertText(suffix)
    // Observe the committed stage and the actual editor value in the same
    // WebView poll. Neither the SQLite reader nor a screenshot delays the kill.
    await ctx.page.waitForFunction(value => {
      const ready = document.querySelector('[data-testid="checkpoint-ready"]')
      const area = document.querySelector('textarea[aria-label="正文"]')
      return ready?.dataset.checkpointLength === String(value.length) && area?.value === value
    }, text, { timeout: 5000 })
    const markedAt = performance.now()
    await ctx.crashFixture()
    const exitedAt = performance.now()

    const after = await readDisk(ctx)
    assert.deepEqual(after.chapter, before.chapter, 'ordinary autosave committed before the injected exit')
    assert.deepEqual(after.revisions, before.revisions)
    assert.deepEqual(addedReceipts(before, after).map(item => item.kind), ['checkpoint.stage'])
    const pending = available(after)
    assert.equal(pending.length, 1)
    const [draft] = pending
    assert.deepEqual(after.checkpoints.filter(item => item.id !== draft.id), before.checkpoints)
    assert.equal(draft.environment_id, 'development')
    assert.equal(draft.project_id, before.chapter.project)
    assert.equal(draft.entity_id, before.chapter.document)
    assert.equal(draft.session_status, 'closed')
    assert.equal(draft.idempotency_key, 'checkpoint.stage:' + before.chapter.id)
    assert.equal(draft.base_revision, before.chapter.revision)
    assert.equal(draft.recovery_transaction_id, null)
    assert.equal(draft.consumed_at, null)
    assert.deepEqual(draft.buffer, {
      schema: 'vss.chapter-draft.v1',
      project_id: before.chapter.project,
      work_id: before.chapter.work,
      document_id: before.chapter.document,
      chapter_id: before.chapter.id,
      block_id: before.chapter.block,
      actor_id: draft.buffer.actor_id,
      base_revision: before.chapter.revision,
      base_block_revision: before.chapter.block_revision,
      base_text_hash: digest(before.chapter.text),
      text,
    })
    assert.ok(draft.buffer.actor_id)
    samples.push({
      label,
      id: draft.id,
      chapter: before.chapter.id,
      baseRevision: draft.base_revision,
      bytes: Buffer.byteLength(text),
      sha256: digest(text),
      checkpointSha256: draft.buffer_hash,
      inputToCheckpointMs: Math.round(markedAt - inputAt),
      checkpointToExitMs: Math.round(exitedAt - markedAt),
    })
    return { after, draft }
  }

  const baseline = '　潮水退去，石阶上留了两行脚印。\n\n她把纸船折好。'
  await ctx.launch()
  await ctx.createProject()
  await ctx.draft().fill(baseline)
  await clean()
  const initial = await readDisk(ctx)
  assert.equal(initial.chapter.text, baseline)
  const recovery = await crashAfterCheckpoint('recover',
    initial, '\n\n𠮷野来送信。　e\u0301 🪶\n')

  await ctx.launch()
  await openFixture()
  await openComparison(recovery.after, recovery.draft)
  await ctx.snap('01-recovery-compare')
  await control('later').click()
  await libraryOpen().waitFor()
  assert.equal(await dialog().count(), 0)
  assert.equal(await ctx.draft().count(), 0)
  assert.deepEqual(await readDisk(ctx), recovery.after)
  await ctx.snap('02-recovery-later-library')
  await ctx.pass('An abrupt exit leaves the exact checkpoint and saved chapter distinct. Later returns to the library with both intact')
  await ctx.closeWindow()

  await ctx.launch()
  await openFixture()
  await openComparison(recovery.after, recovery.draft)
  assert.deepEqual(await readDisk(ctx), recovery.after)
  await control('use').click()
  await control('confirm').waitFor()
  await ctx.page.waitForFunction(() => document.activeElement?.dataset.testid === 'recovery-cancel')
  await ctx.denyWrites()
  try {
    await control('confirm').click()
    await dialog().getByRole('alert').filter({ hasText: '项目正被占用' }).waitFor()
    await control('confirm').and(ctx.page.locator(':enabled')).waitFor()
    await openComparison(recovery.after, recovery.draft)
    assert.deepEqual(await readDisk(ctx), recovery.after)
    await ctx.snap('03-recovery-sqlite-write-lock')
  } finally {
    await ctx.release()
  }
  await control('confirm').click()
  await dialog().waitFor({ state: 'hidden' })
  const recovered = await readDisk(ctx)
  checkResolution(recovery.after, recovered, recovery.draft, 'recover')
  await editor(recovered)
  await ctx.snap('04-recovery-restored')
  await ctx.pass('A new process redisplays the deferred checkpoint. A real SQLite write lock rolls back recovery, and retry consumes it exactly once')

  const continuation = '\n渡船在雾中靠岸。'
  await ctx.draft().focus()
  await ctx.page.keyboard.press('Control+End')
  await ctx.page.keyboard.insertText(continuation)
  await ctx.page.keyboard.press('Control+s')
  await clean()
  const continued = await readDisk(ctx)
  checkBodyWrite(recovered, continued, recovered.chapter.text + continuation)
  assert.deepEqual(addedReceipts(recovered, continued).map(item => item.kind)
    .filter(kind => kind !== 'checkpoint.stage'), ['chapter.save'])
  assert.deepEqual(available(continued), [])
  await ctx.closeWindow()

  await ctx.launch()
  await openFixture()
  await editor(continued)
  assert.deepEqual(await readDisk(ctx), continued)
  await ctx.pass('Continuing to write after recovery saves once. A new process opens the exact continued text without another recovery prompt')
  const copy = await crashAfterCheckpoint('copy',
    continued, '\n\n另存试稿：纸页背面有一行字。\t　👩‍💻  \n')

  await ctx.launch()
  await openFixture()
  await openComparison(copy.after, copy.draft)
  assert.deepEqual(await readdir(ctx.exportsDir), [])
  await ctx.folderDialog(control('copy'), exportTitle)
  await dialog().and(ctx.page.locator('[aria-busy="false"]')).waitFor()
  await openComparison(copy.after, copy.draft)
  assert.deepEqual(await readDisk(ctx), copy.after)
  assert.deepEqual(await readdir(ctx.exportsDir), [])
  await ctx.snap('05-recovery-copy-cancelled')
  await ctx.folderDialog(control('copy'), exportTitle, ctx.exportsDir)
  await dialog().waitFor({ state: 'hidden' })
  const copied = await readDisk(ctx)
  checkResolution(copy.after, copied, copy.draft, 'copy')
  await editor(copied)
  const files = await readdir(ctx.exportsDir)
  assert.equal(files.length, 1)
  assert.match(files[0], /\.txt$/i)
  const file = join(ctx.exportsDir, files[0])
  const info = await lstat(file, { bigint: true })
  assert.ok(info.isFile() && !info.isSymbolicLink() && info.nlink === 1n)
  assert.equal((await realpath(file)).toLowerCase(), file.toLowerCase())
  const bytes = await readFile(file)
  assert.deepEqual(bytes, Buffer.from(copy.draft.buffer.text, 'utf8'))
  ctx.evidence.recoveryTxt = { file: files[0], bytes: bytes.length, sha256: digest(copy.draft.buffer.text) }
  await ctx.snap('06-recovery-copied-disk-editor')
  await ctx.pass('Cancelling the native TXT picker preserves the checkpoint. Export writes its exact UTF-8 bytes and leaves the disk chapter unchanged')
  const discard = await crashAfterCheckpoint('disk',
    copied, '\n\n这段草稿留待放弃。𠮷\n')

  await ctx.launch()
  await openFixture()
  await openComparison(discard.after, discard.draft)
  await control('disk').click()
  await control('confirm').waitFor()
  await ctx.page.waitForFunction(() => document.activeElement?.dataset.testid === 'recovery-cancel')
  await ctx.snap('07-recovery-confirm-disk')
  await ctx.page.keyboard.press('Enter')
  await control('disk').waitFor()
  assert.deepEqual(await readDisk(ctx), discard.after)
  await control('disk').click()
  await control('confirm').click()
  await dialog().waitFor({ state: 'hidden' })
  const discarded = await readDisk(ctx)
  checkResolution(discard.after, discarded, discard.draft, 'disk')
  await editor(discarded)
  assert.deepEqual(await readdir(ctx.exportsDir), files)
  await ctx.closeWindow()

  await ctx.launch()
  await openFixture()
  await editor(discarded)
  assert.deepEqual(await readDisk(ctx), discarded)
  await ctx.snap('08-recovery-reopened-disk-editor')
  await ctx.pass('Choosing disk requires confirmation with a safe default. Explicit discard neither exports nor changes the disk chapter and does not reappear')
  await ctx.closeWindow()
  assert.deepEqual(await readDisk(ctx), discarded)
}
