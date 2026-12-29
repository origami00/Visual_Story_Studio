// Real manuscript reads, saves and retries in the disposable SQLite project.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'

let fault = false
await runStudio(async ({page, request, open, commands}) => {
  const [{id: projectId}] = (await request('list_projects', {})).value
  const call = async (command, args = {}) => {
    const reply = await request(command, {projectId, ...args})
    assert.equal(reply.error, undefined, command + ' ' + reply.error)
    return reply.value
  }
  const button = name => page.getByRole('button', {name, exact:true})
  const area = page.getByRole('textbox', {name:'正文', exact:true})
  const script = page.locator('[data-kind=script]')
  const first = await area.getAttribute('data-document')
  const read = async () => (await call('refresh_project')).works.find(w => w.chapters.some(c => c.id === first))
  let work = await read()
  const {documentId} = work
  const add = async chapterId => {
    const result = await call('edit_chapters', {documentId, chapterId, expectedRevision:work.revision,
      commandId:randomUUID(), action:{kind:'create', title:work.chapters[0].title}})
    work = result.work
    return result.selectedId
  }
  const save = async (chapterId, text) => {
    work.revision = await call('save_document', {request: {
      projectId, documentId, chapterId, text, expectedRevision:work.revision, commandId:randomUUID(),
    }})
  }
  const lf = text => text.replace(/\r\n?/g, '\n')
  const second = await add(first)
  const third = await add(second)
  const same = '𠮷风吹过🌊'
  const a = '开篇\r\n' + same + '\r\n末尾。'
  const b = same + '\r\n\r' + same + '\n\r\n　续写👩‍💻桥。\r尾声。\n'
  const long = '起\r\n' + '𠮷月光很慢，wave 海风。'.repeat(1100) + '\r尾'
  await save(first, a); await save(second, b); await save(third, long)
  await open()
  const stable = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
  const pane = (container, name) => {
    const panel = container.getByRole('region', {name, exact:true})
    const text = panel.locator('.reader-scroll')
    const edit = panel.getByRole('button', {name:name + '回正文修改'})
    const mode = panel.getByLabel(name + '模式')
    const change = async id => {
      await panel.getByLabel(name + '跳转章节').selectOption(id)
      await stable()
    }
    return {panel, text, edit, mode, change}
  }
  const main = pane(script, '主阅读区')
  const compare = pane(script, '对照阅读区')
  const start = async () => {
    await button('阅读作品').click()
    await main.text.waitFor()
    await stable()
  }
  const select = (reader, start, end) => reader.text.evaluate((el, {start, end}) => {
    el.focus({preventScroll:true})
    const edge = ([id, line, column]) => {
      const p = el.querySelector('[data-reader-id="' + id + '"]').querySelectorAll('p')[line]
      return [p.firstChild instanceof Text ? p.firstChild : p, column]
    }
    getSelection().setBaseAndExtent(...edge(start), ...edge(end))
  }, {start, end})
  const expectPosition = async (id, text, start, end = start) => {
    await page.waitForFunction(id => {
      const area = document.querySelector('[data-kind=script] textarea.prose')
      return area?.dataset.document === id && !area.readOnly && document.activeElement === area
    }, id)
    await stable()
    assert.equal(await area.inputValue(), lf(text))
    assert.deepEqual(await area.evaluate(a => [a.selectionStart, a.selectionEnd]), [start, end])
  }
  const saveNow = async () => {
    await area.press('Control+s')
    await page.locator('.save-state.clean').waitFor()
    work = await read()
  }
  await expectPosition(first, a, 0)
  await area.evaluate(a => a.setSelectionRange(1, 3, 'backward'))
  await start()
  await main.change(second)
  await select(main, [second,2,0], [second,2,2])
  await button('返回写作').click()
  await expectPosition(first, a, 1, 3)
  await start()
  await main.change(second)
  await select(main, [second,4,3], [second,2,2])
  await main.edit.click()
  const from = (same + '\n\n𠮷').length
  const to = lf(b).indexOf('👩')
  await expectPosition(second, b, from, to)
  assert.equal(commands.filter(c => c === 'save_document').length, 0)
  await page.keyboard.insertText('改过𠮷')
  await saveNow()
  const edited = same + '\r\n\r𠮷改过𠮷👩‍💻桥。\r尾声。\n'
  assert.deepEqual(work.chapters.map(c => c.text), [a, edited, long])
  await open()
  assert.equal(await area.inputValue(), lf(edited))
  console.log('PASS ordinary return, same titles, repeated lines, backward multi-paragraph selection, mixed endings and reopen')

  await start()
  await main.mode.selectOption('continuous')
  await select(main, [first,1,0], [second,0,2])
  await main.edit.click()
  await main.panel.getByText(/选区跨越章节/).waitFor()
  await select(main, [second,2,'𠮷改过𠮷👩'.length], [second,2,'𠮷改过𠮷👩‍💻'.length])
  await main.edit.click()
  await main.panel.getByText(/组合字符/).waitFor()
  await select(main, [first,1,0], [first,1,same.length])
  await page.keyboard.press('Control+Enter')
  await expectPosition(first, a, 3, 3 + same.length)
  await start()
  await script.getByRole('button',{name:'对照阅读', exact:true}).click()
  await compare.change(second)
  await select(compare, [second,1,0], [second,2,0])
  await compare.edit.click()
  await expectPosition(second, edited, same.length + 1, same.length + 2)
  console.log('PASS continuous reader, cross-chapter and grapheme guards, keyboard and blank line in comparison')

  await start()
  await main.mode.selectOption('chapter')
  await main.change(third)
  const expected = await main.text.evaluate(el => {
    getSelection().removeAllRanges()
    const node = el.querySelectorAll('p')[1].firstChild
    const range = document.createRange()
    const row = i => {
      range.setStart(node, i)
      range.setEnd(node, i + 1)
      return range.getBoundingClientRect().top
    }
    const at = Math.floor(node.length * .72)
    const y = row(at)
    let offset = at
    while (offset > 0 && Math.abs(row(offset - 1) - y) < 2) offset--
    el.scrollTop += y - el.getBoundingClientRect().top - 1
    return {offset: '起\n'.length + offset, scrollTop: el.scrollTop}
  })
  await stable()
  if (process.env.VSS_READER_CAPTURE) await page.screenshot({path:process.env.VSS_READER_CAPTURE + '-main.png'})
  await main.edit.click()
  await expectPosition(third, long, expected.offset)
  assert.ok(await area.evaluate(a => a.scrollTop > 1000))
  await start()
  assert.ok(Math.abs(await main.text.evaluate(el => el.scrollTop) - expected.scrollTop) <= 2)
  assert.equal(await page.evaluate(() => JSON.stringify({...localStorage,...sessionStorage}).includes('月光很慢')), false)
  await button('返回写作').click()
  await expectPosition(third, long, expected.offset)
  console.log('PASS visible line within a long wrapped paragraph, reading anchor and privacy')

  const extra = await call('test_search_second_document', {workId:work.id})
  const extraBook = async () => (await call('refresh_project')).works.find(w => w.documentId === extra.documentId)
  const original = (await extraBook()).chapters[0].text
  await page.setViewportSize({width:1580,height:920})
  await open()
  await expectPosition(third, long, expected.offset)
  await script.locator('.desk-label').click()
  await page.getByRole('menuitem',{name:'左右拆分',exact:true}).click()
  const preview = page.locator('[data-kind=preview]')
  const reference = pane(preview, '主阅读区')
  await preview.getByLabel('对照作品').selectOption(extra.documentId)
  await reference.change(extra.chapterId)
  const chooseOther = () => select(reference, [extra.chapterId,1,0], [extra.chapterId,1,2])
  const refreshes = () => commands.filter(c => c === 'refresh_project').length
  const prior = refreshes()
  await area.dispatchEvent('compositionstart')
  await reference.edit.click()
  assert.equal(refreshes(), prior)
  // The global pointer guard eats clicks during composition. A keyboard
  // request reaching the reader must independently check the IME owner.
  await reference.text.dispatchEvent('keydown', {key:'Enter',code:'Enter',ctrlKey:true})
  await reference.panel.getByText(/请先完成输入法/).waitFor()
  await area.dispatchEvent('compositionend')
  assert.equal(refreshes(), prior)

  await call('test_save_fault', {enabled:true})
  fault = true
  await area.press('Control+End')
  await page.keyboard.insertText('续笔🌊')
  await chooseOther()
  await reference.edit.click()
  await reference.panel.getByText(/未能确认最新正文/).waitFor()
  assert.equal(await area.inputValue(), lf(long) + '续笔🌊')
  assert.equal((await read()).chapters[2].text, long)
  assert.equal(refreshes(), prior)
  await call('test_save_fault', {enabled:false})
  fault = false
  await reference.edit.click()
  const otherAt = lf(original).indexOf('\n') + 1
  await expectPosition(extra.chapterId, original, otherAt, otherAt + 2)
  assert.equal((await read()).chapters[2].text, long + '续笔🌊')
  await page.keyboard.insertText('他稿')
  await saveNow()
  const changed = original.replace('\n副稿','\n他稿')
  assert.equal((await extraBook()).chapters[0].text, changed)
  await open()
  assert.equal(await area.inputValue(), lf(changed))
  console.log('PASS reference document switch, IME, failed save, exact retry and cross-document reopen')

  await button('联动编辑当前章节').click()
  const linked = page.getByRole('textbox', {name:'联动正文', exact:true})
  await linked.evaluate(el => { el.focus(); el.setSelectionRange(2, 4, 'forward') })
  await start()
  await main.change(extra.chapterId)
  await select(main,[extra.chapterId,1,0],[extra.chapterId,1,2])
  await main.edit.click()
  await expectPosition(extra.chapterId, changed, otherAt, otherAt + 2)
  assert.deepEqual(await linked.evaluate(el => [el.selectionStart, el.selectionEnd]), [2,4])
  await start()
  await select(main,[extra.chapterId,1,0],[extra.chapterId,1,2])
  const old = await extraBook()
  const newer = changed.replace('他稿','新稿')
  await call('save_document', {request: {
    projectId, documentId:extra.documentId, chapterId:extra.chapterId,
    expectedRevision:old.revision, commandId:randomUUID(), text:newer,
  }})
  await main.edit.click()
  await main.panel.getByText(/未能确认最新正文/).waitFor()
  assert.ok(await main.text.isVisible())
  assert.equal((await extraBook()).chapters[0].text, newer)
  console.log('PASS primary pane activation, retained linked selection and rejection of a stale manuscript')
}, {
  timeoutMs: 12000,
  expectedError: (cmd, error) => fault && cmd === 'save_document' && error === 'MIGRATION_SQL_FAILED',
})
