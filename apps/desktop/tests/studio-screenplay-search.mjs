import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

let expectStale = false
await runStudio(async ({ page, open, request, commands }) => {
  const projectId = (await request('list_projects', {})).value[0].id
  const call = async (command, args = {}) => {
    const reply = await request(command, { projectId, ...args })
    assert.ok(!reply.error, JSON.stringify(reply))
    return reply.value
  }
  const workId = (await call('refresh_project')).works[0].id
  const title = '长堤摄制本'
  const script = await call('create_screenplay', { workId, title, commandId: randomUUID() })
  const documentId = script.documentId
  const save = (expectedRevision, lines) => call('save_screenplay', {
    request: { kind: 'screenplay', projectId, workId, documentId, expectedRevision, commandId: randomUUID(), lines },
  })
  const repeat = '🌊\r\n潮声第三次响起'
  const lines = Array.from({ length: 102 }, (_, i) => ({ key: randomUUID(), kind: 'action', text: '候场 ' + i }))
  lines[0].text = repeat
  lines[97] = { key: randomUUID(), kind: 'scene_heading', text: '寒夜', scene: { location: '北岸仓库二楼' } }
  lines[99] = { key: randomUUID(), kind: 'dialogue', text: repeat,
    speech: { characterNameSnapshot: '小渔', delivery: '悄声\r\n逐字重复', parenthetical: '不回头' } }
  await save(script.revision, lines)
  await open()
  const prose = page.locator('textarea.prose')
  const initialChapter = await prose.getAttribute('data-document')
  const source = '保留原稿和章节。'
  const button = name => page.getByRole('button', { name, exact: true })
  const results = page.getByRole('list', { name: '搜索结果' }).getByRole('button')
  async function find(text, type = 'text') {
    await button('视图').click()
    await page.getByRole('menuitem', { name: '项目搜索与引用', exact: true }).click()
    await page.getByLabel('查找文字', { exact: true }).fill(text)
    await page.getByLabel('类型', { exact: true }).selectOption(type)
    await button('搜索').click()
    await results.first().waitFor()
  }
  async function preview(index = 0) {
    await results.nth(index).click()
    await button('打开准确命中').waitFor()
  }
  async function jump(index = 0) {
    await preview(index)
    await button('打开准确命中').click()
    await page.getByRole('region', { name: '剧本工作区' }).waitFor()
  }
  async function close() {
    await button('关闭剧本').click()
    await prose.waitFor()
    assert.equal(await prose.inputValue(), source)
    assert.equal(await prose.getAttribute('data-document'), initialChapter)
  }
  async function selection(text, field) {
    await page.waitForFunction(({ text, field }) => {
      const el = document.activeElement
      return (el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement) &&
        (el.dataset.spProperty ?? 'text') === field && el.value.slice(el.selectionStart, el.selectionEnd) === text
    }, { text, field })
  }

  await prose.fill(source)
  await find('潮声第三次')
  assert.equal(await results.count(), 2)
  assert.equal(await results.filter({ hasText: '剧本第 1 段' }).count(), 1)
  assert.equal(await results.filter({ hasText: '剧本第 100 段' }).count(), 1)
  // SQLite order is by item UUID, not script position. Inspect both identical
  // results and require two distinct targets on opposite sides of the pager.
  const visited = new Set()
  for (const index of [0, 1]) {
    if (index) await find('潮声第三次')
    const paragraph = (await results.nth(index).innerText()).match(/剧本第 (\d+) 段/)
    assert.ok(paragraph)
    await jump(index)
    await selection('潮声第三次', 'text')
    const key = await page.locator('textarea[data-sp-key]:focus').getAttribute('data-sp-key')
    assert.equal(key, lines[Number(paragraph[1]) - 1].key)
    visited.add(key)
    await close()
  }
  assert.deepEqual(visited, new Set([lines[0].key, lines[99].key]))
  assert.equal(commands.filter(x => x === 'save_screenplay').length, 0)

  await page.setViewportSize({ width: 840, height: 650 })
  await find('仓库二楼')
  await jump()
  await selection('仓库二楼', 'scene/location')
  await close()
  await find('逐字重复')
  await jump()
  await selection('逐字重复', 'speech/delivery')
  await page.keyboard.insertText('逐字确认')
  await button('保存剧本').click()
  await close()
  await open()
  const updated = await call('open_screenplay', { documentId })
  assert.equal(updated.revision, script.revision + 2)
  assert.equal(updated.lines[99].speech.delivery, '悄声\r\n逐字确认')
  assert.equal(updated.lines[99].text, repeat)
  assert.deepEqual(updated.lines.slice(0, 99), lines.slice(0, 99))
  await find('逐字确认')
  await jump()
  await selection('逐字确认', 'speech/delivery')
  await close()

  await find('摄制本', 'document')
  await jump()
  assert.equal(await page.locator('.variant-header mark').innerText(), '摄制本')
  await close()

  await find('逐字确认')
  await preview()
  const reads = commands.filter(x => x === 'open_screenplay').length
  const changed = structuredClone(updated.lines)
  changed[99].speech.delivery = '合成新值'
  await save(updated.revision, changed)
  expectStale = true
  await button('打开准确命中').click()
  // A screenplay save replaces DocumentItems even when the logical line key
  // survives. Neither a missing occurrence nor a stale record may open an editor.
  await page.getByRole('alert').filter({ hasText: '请重新搜索' }).waitFor()
  assert.equal(await page.getByRole('region', { name: '剧本工作区' }).count(), 0)
  expectStale = false
  assert.equal(commands.filter(x => x === 'open_screenplay').length, reads)
  await button('关闭搜索').click()
  assert.equal(await prose.inputValue(), source)
  await find('合成新值')
  await jump()
  await selection('合成新值', 'speech/delivery')
  await close()
  console.log('PASS precise screenplay elements, pagination, metadata, CRLF edit, verified reopen, title and stale targets')
}, { timeoutMs: 45000, startupTimeoutMs: 900000,
  expectedError: (cmd, error) => expectStale && cmd === 'project_search_resolve' && ['SEARCH_STALE', 'SEARCH_TARGET_UNAVAILABLE'].includes(error) })
