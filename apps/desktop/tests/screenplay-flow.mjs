// Run from apps/desktop with node tests/screenplay-flow.mjs. Requires system Edge.
// This exercises the real React module with a synthetic host, never Tauri or SQLite.
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { mkdir, mkdtemp } from 'node:fs/promises'
import { createServer } from 'node:http'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { createServer as createVite } from 'vite'
import { exerciseGuards } from './screenplay-guards.mjs'

const root = fileURLToPath(new URL('../', import.meta.url))
const fixture = 'tests/screenplay-fixture.html'
const parent = process.env.VSS_SCREENPLAY_SHOTS
let output
if (parent) {
  await mkdir(resolve(parent), { recursive: true })
  output = await mkdtemp(join(resolve(parent), 'screenplay-'))
  console.log('Screenshots', output)
}
const errors = []
const pass = message => console.log('PASS', message)
const snap = async (page, name) => {
  if (output) await page.screenshot({ path: join(output, name + '.png'), animations: 'disabled' })
}

async function geometry(page, area) {
  await page.evaluate(() => document.fonts.ready.then(() => undefined))
  const dimensions = await page.locator('#studio').evaluate(studio => ({
    width: studio.scrollWidth, height: studio.scrollHeight, innerWidth, innerHeight,
    ink: getComputedStyle(studio).color,
  }))
  assert.ok(dimensions.width <= dimensions.innerWidth + 1 && dimensions.height <= dimensions.innerHeight + 1,
    'Studio overflows its viewport ' + JSON.stringify(dimensions))
  await area.scrollIntoViewIfNeeded()
  const visible = await area.evaluate(node => {
    const r = node.getBoundingClientRect()
    return r.width > 80 && r.height > 12 && r.left >= -1 && r.right <= innerWidth + 1 &&
      document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) === node
  })
  assert.ok(visible, 'The active screenplay text area must be reachable')
  return dimensions.ink
}

async function exercise(page) {
  const button = name => page.getByRole('button', { name, exact: true })
  const field = key => page.locator('textarea[data-sp-key="' + key + '"]')
  const kind = page.locator('select[aria-label="元素类型"]')
  const search = page.getByLabel('筛选场号、场景或人物', { exact: true })
  const scene = name => page.locator('nav[aria-label="场次导航"] button').filter({ hasText: name })
  const state = () => page.evaluate(() => window.screenplayFixture.state())
  const focus = key => page.waitForFunction(id => document.activeElement?.dataset.spKey === id, key)
  const save = button('保存剧本')
  const alert = page.getByRole('alert')
  await field('first').waitFor()
  const original = (await state()).saved
  const dark = await geometry(page, field('first'))
  await snap(page, '01-editor-dark')
  await button('临开船前').click()
  await button('交班').click()
  assert.equal(await button('旧版交班（已归档）').isDisabled(), true)
  const refs = await page.evaluate(() => window.screenplayFixture.inspected())
  assert.equal(refs.length, 2)
  assert.equal(refs[0].documentNodeLinkId, 'script-first')
  assert.equal(refs[0].nodeId, 'node')
  assert.equal(refs[0].chapter, undefined)
  assert.deepEqual(refs[1].chapter, { linkId: 'l-0', chapterId: 'c-0', variantId: 'v',
    documentId: 'novel', documentRevision: 23 })
  assert.equal((await state()).attempts.length, 0)
  pass('Verified scene links open the correct outline node and chapter, with archived chapters disabled')

  await field('cue').press('End')
  await field('cue').press('Enter')
  const added = page.locator('textarea[data-sp-key]:focus')
  await page.waitForFunction(() => document.querySelector('select[aria-label="元素类型"]')?.value === 'dialogue')
  const key = await added.getAttribute('data-sp-key')
  assert.ok(key && !original.lines.some(line => line.key === key))
  const speech = field(key)
  assert.equal(await speech.inputValue(), '')
  await button('撤销').click()
  await speech.waitFor({ state: 'detached' })
  assert.equal(await field('cue').inputValue(), '林遥')
  await button('重做').click()
  await speech.waitFor()
  await speech.press('Tab')
  assert.notEqual(await kind.inputValue(), 'dialogue')
  await speech.press('Shift+Tab')
  assert.equal(await kind.inputValue(), 'dialogue')
  pass('Enter creates dialogue, undo/redo restores its key, and element cycling is reversible')

  // Synthetic events exercise the composition guard, not a physical Windows IME.
  const phrase = '过了河，我还能寄信吗？ 𠮷野 🪶'
  await speech.focus()
  const keys = () => page.locator('textarea[data-sp-key]').evaluateAll(nodes => nodes.map(n => n.dataset.spKey))
  const before = await keys()
  await speech.evaluate((area, value) => {
    area.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    set.call(area, value)
    area.dispatchEvent(new InputEvent('input', {
      inputType: 'insertCompositionText', isComposing: true, data: value, bubbles: true,
    }))
    for (const init of [{ key: 'Enter', code: 'Enter', isComposing: true, keyCode: 229 },
      { key: 's', code: 'KeyS', ctrlKey: true }]) {
      area.dispatchEvent(new KeyboardEvent('keydown', { ...init, bubbles: true, cancelable: true }))
    }
  }, phrase)
  assert.deepEqual(await keys(), before)
  assert.equal((await state()).attempts.length, 0)
  await speech.evaluate((area, value) => {
    area.dispatchEvent(new CompositionEvent('compositionend', { data: value, bubbles: true }))
  }, phrase)
  assert.equal(await speech.inputValue(), phrase)
  pass('Enter and Ctrl+S during composition neither split the line nor save partial input')

  const details = page.locator('aside[aria-label="元素属性"]')
  assert.equal(await details.getByLabel('关联人物').inputValue(), 'test-lin')
  await details.getByLabel('表演提示').fill('压低声音')
  await save.click()
  await alert.waitFor()
  const unknown = await state()
  assert.equal(unknown.attempts.length, 1)
  assert.equal(unknown.commits, 1)
  assert.equal(await speech.inputValue(), phrase)
  await save.click()
  await alert.waitFor({ state: 'hidden' })
  const retry = await state()
  assert.equal(retry.attempts.length, 2)
  assert.deepEqual(retry.attempts[1], retry.attempts[0])
  assert.equal(retry.commits, 1)
  assert.equal(retry.saved.revision, original.revision + 1)
  const line = retry.saved.lines.find(row => row.key === key)
  assert.equal(line.text, phrase)
  assert.equal(line.kind, 'dialogue')
  assert.equal(line.speech.characterId, 'test-lin')
  assert.equal(line.speech.parenthetical, '压低声音')
  assert.deepEqual(retry.saved.lines.filter(row => row.key !== key), original.lines)
  pass('A lost reply replays one identical command, preserving cast, raw line breaks and read-only material')

  const previous = await speech.elementHandle()
  await page.evaluate(() => window.screenplayFixture.reopen())
  await previous.waitForElementState('hidden')
  assert.equal(await speech.inputValue(), phrase)
  await search.fill('河湾站台')
  await scene('河湾站台').click()
  await focus('second')
  assert.equal(await field('second').inputValue(), '河湾站台')
  const locked = field('locked')
  assert.equal(await locked.evaluate(node => node.readOnly), true)
  await locked.focus()
  await page.keyboard.insertText('误改')
  assert.equal(await locked.inputValue(), '渡轮从雾里露出一盏绿灯。')
  await search.fill('林遥')
  await search.press('Enter')
  await focus('cue')
  await search.fill('')
  pass('Remounting from the saved snapshot, navigating scenes and cast, and refusing changes to a reference')

  await button('阅读').click()
  const read = page.locator('section[aria-label="剧本阅读"]')
  await read.waitFor()
  assert.ok((await read.innerText()).includes(phrase))
  assert.ok((await read.innerText()).includes('（压低声音）'))
  assert.ok((await read.innerText()).includes('2A'))
  await snap(page, '02-reading')
  await button('打印预览').click()
  const print = page.locator('section[aria-label="剧本 A4 打印预览"]')
  await print.locator('article').first().waitFor()
  assert.ok(await print.locator('article').count() >= 2)
  const body = await print.locator('[data-proof-key="log"]').allTextContents()
  assert.ok(body.length >= 2)
  assert.equal(body.join(''), original.lines.find(row => row.key === 'log').text)
  assert.equal(await print.locator('article').evaluateAll(pages => pages.every(sheet =>
    Math.abs(sheet.offsetHeight - 297 * 96 / 25.4) < 3 && sheet.scrollHeight <= sheet.clientHeight + 1 &&
    sheet.scrollWidth <= sheet.clientWidth + 1)), true, 'A4 pages must fit their physical size')
  await snap(page, '03-print')
  await print.getByText(phrase, { exact: true }).click()
  await focus(key)
  assert.equal(await speech.inputValue(), phrase)
  assert.equal((await state()).attempts.length, 2)
  pass('Reading and A4 preview preserve a multi-page Unicode passage and return focus to the source')

  await page.setViewportSize({ width: 760, height: 550 })
  await page.locator('#studio').evaluate(studio => { studio.dataset.theme = 'light' })
  await button('场次').waitFor()
  assert.notEqual(await geometry(page, speech), dark)
  await snap(page, '04-editor-narrow-light')
  await button('场次').click()
  await search.waitFor()
  await scene('河湾站台').click()
  await focus('second')
  await geometry(page, field('second'))
  await button('属性').click()
  await details.waitFor()
  assert.equal(await details.getByLabel('场号', { exact: true }).inputValue(), '2A')
  await snap(page, '05-properties')
  await button('属性').click()
  await button('阅读').click()
  await read.waitFor()
  await button('编辑').click()
  await field('second').waitFor()
  assert.deepEqual(await state(), retry)
  pass('Narrow light theme keeps the editor, scene navigation and preview reachable without extra saves')

  await page.setViewportSize({ width: 1400, height: 850 })
  await button('导出 Fountain').click()
  const dialog = page.getByRole('dialog', { name: '导出 Fountain' })
  const fountain = await dialog.getByLabel('Fountain 文本').inputValue()
  assert.ok(fountain.includes(phrase) && fountain.includes('林遥'))
  for (const secret of [key, 'test-project', 'test-work', 'test-script', 'test-lin', retry.attempts[0].commandId]) {
    assert.ok(!fountain.includes(secret), 'Fountain leaked an internal identifier')
  }
  await dialog.getByRole('button', { name: '关闭', exact: true }).click()
  await button('导入 Fountain').click()
  const input = page.getByRole('dialog', { name: '导入 Fountain' })
  await input.getByLabel('Fountain 文本').fill('INT. 岸边邮局 - DAY\n\n@林遥\n您的信到了。')
  await button('预览导入').click()
  await button('追加到文末').waitFor()
  assert.equal(await scene('岸边邮局').count(), 0)
  await snap(page, '06-fountain')
  await button('追加到文末').click()
  await scene('岸边邮局').waitFor()
  await button('撤销').click()
  await scene('岸边邮局').waitFor({ state: 'detached' })
  assert.deepEqual(await state(), retry)
  await button('重做').click()
  await scene('岸边邮局').click()
  await page.keyboard.press('Control+s')
  await page.waitForFunction(() => window.screenplayFixture.state().commits === 2)
  const appended = (await state()).saved
  const kept = retry.saved.lines.length
  assert.deepEqual(appended.lines.slice(0, kept), retry.saved.lines)
  const imported = appended.lines.slice(kept)
  assert.ok(imported.some(row => row.kind === 'character_cue' && row.text === '林遥'))
  assert.ok(imported.some(row => row.kind === 'dialogue' && row.text === '您的信到了。'))
  assert.ok(imported.every(row => !row.speech?.characterId), 'Matching names must not auto-link cast')
  pass('Fountain export hides IDs and import appends one undoable group without auto-linking names')
}

const server = createServer()
const vite = await createVite({
  root, configFile: false, envDir: false, logLevel: 'error', appType: 'mpa',
  optimizeDeps: { entries: [fixture] },
  server: { middlewareMode: true, watch: null, hmr: { server }, cors: false },
})
server.on('request', vite.middlewares)
let browser
let page
try {
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const base = 'http://127.0.0.1:' + server.address().port
  browser = await chromium.launch({ channel: 'msedge', headless: true })
  page = await browser.newPage({ viewport: { width: 1400, height: 850 }, serviceWorkers: 'block' })
  page.setDefaultTimeout(20_000)
  page.on('pageerror', error => errors.push(error.message))
  page.on('websocket', socket => {
    if (new URL(socket.url()).origin !== base.replace('http:', 'ws:')) errors.push('Off-origin WebSocket')
  })
  await page.route('**/*', route => {
    if (new URL(route.request().url()).origin === base) return route.continue()
    errors.push('Blocked non-fixture request')
    return route.abort()
  })
  await page.goto(base + '/' + fixture, { waitUntil: 'domcontentloaded', timeout: 60_000 })
  await exercise(page)
  await exerciseGuards(page, pass)
  assert.deepEqual(errors, [])
  pass('Synthetic Edge flow completed without page errors or external requests')
} catch (error) {
  if (page && !page.isClosed()) await snap(page, 'failure').catch(() => {})
  console.error('Browser errors', errors)
  throw error
} finally {
  try {
    await browser?.close()
  } finally {
    await vite.close()
    if (server.listening) {
      const closed = once(server, 'close')
      server.close()
      server.closeAllConnections()
      await closed
    }
  }
}
