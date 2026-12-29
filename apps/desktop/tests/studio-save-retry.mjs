// Synthetic Chromium window signals and reply faults. The writer, checkpoint,
// chapter transaction, receipt verification and reopened SQLite file are real.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'

const original = '　原稿。\n\n旧渡口的灯。🌊'
const latest = original + '\n船已靠岸。𠮷'
const uncertain = latest + '\n她还没有走。'
let expectedFailure

await runStudio(async ({ page, open, request, commands }) => {
  const prose = page.locator('textarea[aria-label="正文"]')
  const button = name => page.getByRole('button', { name, exact: true })
  const blocked = page.getByRole('dialog', { name: '正文还没有保存', exact: true })
  const [{ id: projectId }] = (await request('list_projects', {})).value
  const chapterId = await prose.getAttribute('data-document')
  const documentId = await page.getByLabel('当前作品', { exact: true }).inputValue()
  const native = async (command, payload = {}) => {
    const reply = await request(command, { projectId, ...payload })
    assert.equal(reply.error, undefined, command + ': ' + reply.error)
    return reply.value
  }
  async function readDisk() {
    const { works, drafts } = await native('refresh_project')
    const work = works.find(w => w.documentId === documentId)
    const chapter = work.chapters.find(c => c.id === chapterId)
    return { revision: work.revision, text: chapter.text, drafts }
  }
  const confirmInput = action => prose.evaluate((area, action) => {
    area.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: area.value.split('\n').at(-1) }))
    if (action === 'close') window.synthetic.close()
    else area.dispatchEvent(new KeyboardEvent('keydown', {
      bubbles: true, cancelable: true, key: 's', code: 'KeyS', ctrlKey: true,
    }))
  }, action)
  const base = await readDisk()
  await prose.fill(original)
  await prose.press('ControlOrMeta+s')
  await page.locator('.save-state.clean').waitFor()
  const saved = { text: original, revision: base.revision + 1, drafts: [] }
  assert.deepEqual(await readDisk(), saved)

  // Close in the same event turn as compositionend. The ordinary stage timer
  // cannot run before this close. The SQL trigger rejects only the manuscript.
  await native('test_save_fault', { enabled: true })
  expectedFailure = 'MIGRATION_SQL_FAILED'
  const before = commands.length
  await prose.dispatchEvent('compositionstart')
  await prose.fill(original + '\nchuan')
  await page.evaluate(() => window.synthetic.close())
  await page.getByText('请先完成输入法组词，再保存或切换。', { exact: true }).waitFor()
  assert.equal(await page.evaluate(() => window.synthetic.closed), false)
  assert.deepEqual(commands.slice(before).filter(c => ['save_document', 'stage_checkpoint'].includes(c)), [])
  await prose.fill(latest)
  await confirmInput('close')
  await blocked.waitFor()
  assert.equal(await prose.inputValue(), latest)
  assert.deepEqual(await readDisk(), saved)
  assert.equal(await page.evaluate(() => window.synthetic.closed), false)
  await native('test_save_fault', { enabled: false })
  expectedFailure = undefined
  await button('继续编辑').click()
  await page.getByTestId('checkpoint-ready').waitFor()
  await page.locator('.save-state.error').waitFor()
  const staged = await readDisk()
  assert.deepEqual({ ...staged, drafts: [] }, saved)
  assert.equal(staged.drafts.length, 1)
  const [draft] = staged.drafts
  assert.deepEqual([draft.documentId, draft.chapterId, draft.baseRevision, draft.text, draft.canRestore],
    [documentId, chapterId, saved.revision, latest, true])
  const cancelled = commands.length
  await prose.dispatchEvent('compositionstart')
  await prose.fill(latest + 'chuan')
  await prose.fill(latest)
  await prose.dispatchEvent('compositionend')
  await page.getByTestId('checkpoint-ready').waitFor()
  await page.locator('.save-state.error').waitFor()
  assert.deepEqual(commands.slice(cancelled).filter(c => ['save_document', 'stage_checkpoint'].includes(c)), [])
  await button('重试').click()
  await page.locator('.save-state.clean').waitFor()
  const retried = { text: latest, revision: saved.revision + 1, drafts: [] }
  assert.deepEqual(await readDisk(), retried)
  console.log('Passed IME guard, rejected close, recoverable checkpoint and explicit retry')

  // A real save commits, then the IPC adapter loses the response. After the
  // author undoes the edit, lose the first receipt reply too. A missing boolean
  // must never be interpreted as uncommitted or the window would close early.
  await page.evaluate(() => {
    const invoke = window.__TAURI_INTERNALS__.invoke
    const proof = window.saveProof = { writes: [], checks: [] }
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      const reply = await invoke(command, args)
      if (command === 'save_document' && proof.writes.push({ ...args, reply }) === 1) return null
      if (command === 'check_document_save' && proof.checks.push({ ...args, reply }) === 1) return null
      return reply
    }
  })
  await prose.fill(uncertain)
  await page.locator('.save-state.error').waitFor()
  assert.equal(await page.getByTestId('checkpoint-ready').count(), 0)
  const committed = { text: uncertain, revision: retried.revision + 1, drafts: [] }
  assert.deepEqual(await readDisk(), committed)
  await prose.fill(latest)
  await page.evaluate(() => window.synthetic.close())
  await blocked.waitFor()
  assert.equal(await page.evaluate(() => window.synthetic.closed), false)
  assert.equal(await prose.inputValue(), latest)
  assert.deepEqual(await readDisk(), committed)
  await button('重试并关闭').click()
  await page.waitForFunction(() => window.synthetic.closed)
  const { writes, checks } = await page.evaluate(() => window.saveProof)
  assert.deepEqual(checks, Array(2).fill({ request: writes[0].request, previous: latest, reply: true }))
  assert.equal(writes.length, 2)
  assert.notEqual(writes[0].request.commandId, writes[1].request.commandId)
  assert.equal(writes[1].request.expectedRevision, committed.revision)
  await open()
  assert.equal(await prose.inputValue(), latest)
  const corrected = { text: latest, revision: committed.revision + 1, drafts: [] }
  assert.deepEqual(await readDisk(), corrected)
  console.log('Passed missing replies, exact native receipt, corrected draft and reopen')

  // A generic manuscript error does not tell the client if a write committed.
  // Verify the missing receipt first. Hold the next successful reply so the
  // close guard has to wait for a genuine write on the verified old baseline.
  await native('test_search_fault', { enabled: true })
  expectedFailure = '无法访问作品数据，请检查项目文件和磁盘空间。'
  await page.evaluate(() => {
    const invoke = window.__TAURI_INTERNALS__.invoke
    const proof = window.saveProof = { writes: [] }
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === 'save_document') proof.writes.push(args.request)
      const reply = await invoke(command, args)
      if (command === 'check_document_save') proof.committed = reply
      if (command === 'save_document') {
        await new Promise(resolve => { window.releaseSave = resolve })
      }
      return reply
    }
  })
  const unsent = '这次请求未落盘。'
  await prose.fill(unsent)
  await page.locator('.save-state.error').waitFor()
  await native('test_search_fault', { enabled: false })
  expectedFailure = undefined
  const interrupted = await readDisk()
  assert.deepEqual({ ...interrupted, drafts: [] }, corrected)
  assert.deepEqual(interrupted.drafts.map(d => d.text), [unsent])
  const final = latest + '\n船离岸时，灯熄了。'
  await prose.fill(final)
  await page.evaluate(() => window.synthetic.close())
  await page.waitForFunction(() => typeof window.releaseSave === 'function')
  const proof = await page.evaluate(() => window.saveProof)
  assert.equal(proof.committed, false)
  assert.equal(proof.writes.length, 2)
  assert.notEqual(proof.writes[0].commandId, proof.writes[1].commandId)
  assert.equal(proof.writes[1].expectedRevision, corrected.revision)
  assert.equal(await page.evaluate(() => window.synthetic.closed), false)
  await page.evaluate(() => window.releaseSave())
  await page.waitForFunction(() => window.synthetic.closed)
  await open()
  assert.equal(await prose.inputValue(), final)
  const lastSave = { text: final, revision: corrected.revision + 1, drafts: [] }
  assert.deepEqual(await readDisk(), lastSave)
  console.log('Passed absent receipt, delayed final acknowledgement and second reopen')

  // A stale checkpoint must not stand in for the last edit. Reload without
  // running the window-close callback, then recover through the real dialog.
  await native('test_save_fault', { enabled: true })
  expectedFailure = 'MIGRATION_SQL_FAILED'
  const earlier = final + '\n较早的草稿。'
  const recovered = final + '\n潮退后，远处传来船笛。'
  await prose.dispatchEvent('compositionstart')
  await prose.fill(earlier)
  await confirmInput('save')
  await page.locator('.save-state.error').waitFor()
  await page.getByTestId('checkpoint-ready').waitFor()
  await prose.dispatchEvent('compositionstart')
  await prose.fill(recovered)
  await confirmInput('close')
  await blocked.waitFor()
  assert.deepEqual((await readDisk()).drafts.map(d => d.text), [earlier])
  await native('test_save_fault', { enabled: false })
  expectedFailure = undefined
  await button('继续编辑').click()
  await page.getByTestId('checkpoint-ready').waitFor()
  await open()
  const recovery = page.getByTestId('recovery-dialog')
  await recovery.waitFor()
  const restarted = await readDisk()
  assert.deepEqual({ ...restarted, drafts: [] }, lastSave)
  assert.deepEqual(restarted.drafts.map(d => d.text), [recovered])
  await recovery.getByTestId('recovery-use').click()
  await recovery.getByTestId('recovery-confirm').click()
  await recovery.waitFor({ state: 'detached' })
  assert.equal(await prose.inputValue(), recovered)
  await open()
  assert.equal(await prose.inputValue(), recovered)
  assert.deepEqual(await readDisk(), { text: recovered, revision: lastSave.revision + 1, drafts: [] })
  console.log('Passed Ctrl+S rejection, stale checkpoint replacement, recovery confirmation and reopen')
}, {
  startupTimeoutMs: 900000,
  timeoutMs: 30000,
  expectedError: (command, error) => command === 'save_document' && error === expectedFailure,
})
