// Alter IPC replies only. Selection, checkpoint creation, anchor adjustment
// and both replays all run against the disposable SQLite project.
import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let receipts = 0, stale = false
await runStudio(async ({page, request, open, commands}) => {
  const [{id: projectId}] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const reply = await request(command, {projectId, ...args})
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const body = page.locator('textarea.prose')
  const first = await body.getAttribute('data-document')
  const read = async () => (await call('refresh_project')).works.find(w => w.chapters.some(c => c.id === first))
  let work = await read()
  const {documentId, id: workId} = work
  const add = async (chapterId, title) => {
    const result = await call('edit_chapters', {documentId, chapterId, expectedRevision: work.revision,
      commandId: randomUUID(), action: {kind: 'create', title}})
    work = result.work
    return result.selectedId
  }
  const save = async (chapterId, text) => {
    work.revision = await call('save_document', {request: {
      projectId, documentId, chapterId, text, expectedRevision: work.revision, commandId: randomUUID(),
    }})
  }
  const second = await add(first, work.chapters[0].title)
  const third = await add(second, '未选择的章节')
  const query = '𠮷X', replacement = '🌊\n新'
  const lf = value => value.replace(/\r\n?/g, '\n')
  const a = Array.from({length: 62}, (_, i) => '第' + (i + 1) + '段' + query + '尾' + ['\r\n','\n','\r'][i % 3]).join('')
  const b = '起' + query + '\r中' + query + '\n末' + query
  const c = '不变' + query + '\r\n终'
  await save(first, a); await save(second, b); await save(third, c)
  const base = work.revision
  const hits = [...lf(a).matchAll(/𠮷X/g)]
  const annotate = async i => (await call('change_annotation', {request: {
    workId, documentId, expectedRevision: base, commandId: randomUUID(), action: {
      op: 'create', kind: 'author_note', body: '合成批注' + i, target: {chapterId: first, start: hits[i-1].index, quote: query},
    },
  }})).id
  const retained = await annotate(40), removed = await annotate(2)
  await open()
  await page.evaluate(() => {
    const api = window.__TAURI_INTERNALS__, invoke = api.invoke
    window.replaceRequests = []
    api.invoke = async (cmd, args) => {
      if (cmd === 'replace_chapters') window.replaceRequests.push(structuredClone(args.request))
      return invoke(cmd, args)
    }
  })
  const button = name => page.getByRole('button', {name, exact: true})
  const dialog = page.getByRole('dialog', {name: '跨章节查找与替换'})
  const hit = (chapter, ordinal) => dialog.getByRole('checkbox', {
    name: '选择第 ' + chapter + ' 章第 ' + ordinal + ' 处', exact: true,
  })
  const row = dialog.locator('.work-search-results article')
  const focused = item => item.evaluate(el => el === document.activeElement)
  const review = dialog.getByRole('region', {name: '确认批量替换'})
  const results = dialog.getByRole('region', {name: '查找和替换预览'})
  const chapters = dialog.locator('.work-search-chapters input')
  const input = name => dialog.getByRole('textbox', {name, exact: true})
  const start = async () => {
    await button('视图').click()
    await page.getByRole('menuitem', {name: '跨章节查找与替换', exact: true}).click()
    await input('跨章查找内容').fill(query)
    await input('跨章替换内容').fill(replacement)
    await button('查找并预览').click()
    await hit(1, 2).waitFor()
    await chapters.first().waitFor()
  }
  const show = async () => {
    await button('替换所选命中…').click()
    await dialog.getByText('仅预览已选命中').waitFor()
    await row.first().waitFor()
    assert.ok(await focused(review))
  }
  const consent = dialog.getByRole('checkbox', {name: '我确认只处理已选中的命中，保留未选中的原文。'})
  const confirm = async n => {
    const submit = button('确认替换 ' + n + ' 处')
    assert.ok(await submit.isDisabled())
    await consent.check()
    await submit.click()
  }
  await start()
  assert.ok(await button('替换所选章节…').isDisabled())
  await button('选择全部命中章节').click()
  await hit(1, 2).uncheck()
  await show()
  await dialog.getByText(/有 36 处所选结果所在的页面尚未打开/).waitFor()
  await button('返回预览').click()
  await button('清空选择').click()
  await hit(1, 2).check()
  await button('下一页').click()
  await hit(1, 31).waitFor()
  assert.ok(await focused(results))
  await button('选择本页').click()
  await hit(1, 40).uncheck()
  await button('下一页').click()
  await hit(3, 1).waitFor()
  await button('选择本页').click()
  await button('清空本页').click()
  assert.equal(await hit(3, 1).isChecked(), false)
  await hit(1, 62).check()
  await chapters.nth(1).check()
  await hit(2, 2).uncheck()
  assert.deepEqual(await chapters.evaluateAll(nodes => nodes.map(node => node.indeterminate)), [true, true, false])
  await button('上一页').click()
  assert.ok(await hit(1, 31).isChecked())
  assert.equal(await hit(1, 40).isChecked(), false)
  await button('下一页').click()
  await dialog.getByText(/第 61–66 处 .*本页已选 3 处/).waitFor()
  assert.equal(await row.count(), 6)
  if (process.env.VSS_REPLACE_CAPTURE) await page.screenshot({path: process.env.VSS_REPLACE_CAPTURE + '-browse.png'})
  await page.setViewportSize({width: 750, height: 510})
  assert.ok(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth))
  await show()
  await dialog.getByText(/2 章中的 33 处，保留其余 33 处/).waitFor()
  assert.equal(await row.count(), 30)
  assert.match(await row.first().innerText(), /第 1 章第 2 处/)
  assert.equal(await row.locator('ins').first().textContent(), replacement)
  await consent.check()
  await button('下一页').click()
  await dialog.getByText(/第 31–33 处/).waitFor()
  assert.ok(await focused(results))
  assert.ok(await results.evaluate(el =>
    el.querySelector('ins').getBoundingClientRect().bottom <= el.getBoundingClientRect().bottom))
  assert.equal(await consent.isChecked(), false)
  assert.deepEqual(await row.locator('header span:first-child').allTextContents(),
    ['第 1 章第 62 处','第 2 章第 1 处','第 2 章第 3 处'])
  if (process.env.VSS_REPLACE_CAPTURE) await page.screenshot({path: process.env.VSS_REPLACE_CAPTURE + '-review.png'})
  await button('返回预览').click()
  assert.ok(await focused(button('替换所选命中…')))
  assert.ok(await hit(1, 62).isChecked())
  assert.equal(commands.includes('replace_chapters'), false)
  await input('跨章替换内容').fill('换稿')
  await input('跨章替换内容').fill(replacement)
  await show()
  await confirm(33)
  await dialog.getByRole('alert').waitFor()
  assert.ok(await focused(button('替换所选命中…')))
  assert.equal(await body.inputValue(), lf(a))
  await show()
  await confirm(33)
  const success = dialog.getByText('替换完成，请重新查找核对。')
  await dialog.getByRole('alert').or(success).waitFor()
  assert.equal(await success.isVisible(), false, 'same revision and edit count but a different selected occurrence')
  assert.match(await dialog.getByRole('alert').innerText(), /回执与预览不符/)
  assert.equal(await body.inputValue(), lf(a))
  await show()
  await confirm(33)
  await dialog.getByText('替换完成，请重新查找核对。').waitFor()
  assert.ok(await focused(input('跨章查找内容')))
  await dialog.getByRole('button', {name: '关闭', exact: true}).click()
  const requests = await page.evaluate(() => window.replaceRequests)
  assert.equal(requests.length, 3)
  assert.deepEqual(requests[0], requests[1])
  assert.deepEqual(requests[0], requests[2])
  const sha = raw => createHash('sha256').update(raw).digest('hex')
  const ordinals = [2, ...Array.from({length: 30}, (_, i) => 31 + i).filter(i => i !== 40), 62]
  assert.deepEqual(requests[0].targets, [
    {chapterId: first, sha256: sha(a), count: 31, selection: {mode: 'include', total: 62, ordinals}},
    {chapterId: second, sha256: sha(b), count: 2, selection: {mode: 'exclude', total: 3, ordinals: [2]}},
  ])
  work = await read()
  assert.equal(work.revision, base + 2)
  let i = 0
  const aAfter = a.replaceAll(query, () => ordinals.includes(++i) ? '🌊\r\n新' : query)
  assert.deepEqual(work.chapters.map(chapter => chapter.text), [aAfter, '起🌊\r新\r中' + query + '\n末🌊\r新', c])
  const rows = await call('list_annotations', {workId, documentId, expectedRevision: work.revision})
  assert.equal(rows.find(note => note.id === retained).start, hits[39].index + 10)
  assert.equal(rows.find(note => note.id === removed).start, null)
  assert.equal(await page.evaluate(term => JSON.stringify({...localStorage, ...sessionStorage}).includes(term), query), false)
  await page.setViewportSize({width: 1216, height: 764})
  await open()
  assert.equal(await body.inputValue(), lf(aAfter))
  console.log('PASS selected-only paging, identical titles, lost and mismatched replies, mixed endings and annotations')

  // Restore the exact original from the existing chapter history controls.
  if (!await page.getByTestId('history-pane').isVisible()) await page.getByTestId('open-history').click()
  await page.getByTestId('history-row').filter({hasText:'批量替换前'}).click()
  await page.waitForFunction(text => document.querySelector('[data-testid=history-preview]')?.textContent === text, a)
  await page.getByTestId('history-restore').click()
  await page.getByTestId('history-confirm').click()
  await page.getByRole('dialog', {name: '恢复历史版本'}).waitFor({state: 'hidden'})
  work = await read()
  assert.equal(work.chapters[0].text, a)
  assert.equal(work.chapters[1].text, '起🌊\r新\r中' + query + '\n末🌊\r新')
  await start()
  await hit(1, 2).check()
  await show()
  await save(third, '较新的正文。')
  stale = true
  await confirm(1)
  await dialog.getByRole('alert').waitFor()
  const after = await read()
  assert.equal(after.revision, work.revision)
  assert.deepEqual(after.chapters.map(c => c.text), [a, work.chapters[1].text, '较新的正文。'])
  console.log('PASS verified history restore and refusal of stale confirmation')
}, {
  timeoutMs: 20000,
  expectedError: (cmd, error) => stale && cmd === 'replace_chapters' && error === 'REVISION_CONFLICT',
  afterReply(cmd, reply) {
    if (cmd !== 'replace_chapters' || reply.error) return
    receipts++
    if (receipts === 1) reply.error = 'MIGRATION_COMMIT_UNKNOWN'
    if (receipts === 2) {
      const chapter = reply.value.chapters[0]
      const other = chapter.text.replace('第1段𠮷X尾\r\n第2段🌊\r\n新尾', '第1段🌊\r\n新尾\r\n第2段𠮷X尾')
      assert.notEqual(other, chapter.text)
      chapter.text = other
    }
  },
})
