// Bundle a synthetic host entirely in memory. Requests never leave Playwright.
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { mkdir, mkdtemp } from 'node:fs/promises'
import { join } from 'node:path'
import { build } from 'vite'
import { chromium } from 'playwright'

const root = fileURLToPath(new URL('../', import.meta.url))
const result = await build({
  root, configFile: false, envDir: false, logLevel: 'warn',
  build: { write: false, minify: false, lib: {
    entry: 'tests/characters-fixture.tsx', fileName: 'cast', formats: ['es'],
  }, rolldownOptions: { output: { codeSplitting: false } } },
  define: { 'process.env.NODE_ENV': JSON.stringify('production') },
})
const files = [result].flat().flatMap(bundle => bundle.output)
const js = files.find(item => item.type === 'chunk' && item.isEntry)
const style = files.find(item => item.fileName.endsWith('.css'))
assert.ok(js && style && !js.imports.length)
const origin = 'http://127.0.0.1:5178'
const routes = new Map([
  ['/characters-test', ['text/html; charset=utf-8', '<!doctype html><html lang="zh-CN"><meta charset="utf-8"><link rel="icon" href="data:,"><link rel="stylesheet" href="/cast.css"><div class="studio" id="root" data-theme="dark"></div><script type="module" src="/cast.js"></script></html>']],
  ['/cast.js', ['text/javascript', js.code]], ['/cast.css', ['text/css', style.source]],
])
const folder = process.env.VSS_CHARACTERS_SHOTS
let shots
if (folder) {
  await mkdir(folder, { recursive: true })
  shots = await mkdtemp(join(folder, 'cast-'))
  console.log('Screenshots', shots)
}
const errors = []
const pass = label => console.log('PASS', label)
const executablePath = process.env.VSS_CHARACTERS_BROWSER
const browser = await chromium.launch({
  ...(executablePath ? { executablePath } : { channel: 'msedge' }),
  headless: true,
})
let page
const shot = async id => {
  if (shots) await page.screenshot({ path: join(shots, id + '.png'), animations: 'disabled' })
}
async function run() {
  page = await browser.newPage({ viewport: { width: 1280, height: 760 }, serviceWorkers: 'block' })
  page.setDefaultTimeout(30_000)
  page.on('pageerror', error => errors.push(error.message))
  await page.route('**/*', route => {
    const url = new URL(route.request().url())
    const resource = url.origin === origin && routes.get(url.pathname)
    if (!resource) { errors.push('Unexpected request'); return route.abort() }
    return route.fulfill({ contentType: resource[0], body: resource[1] })
  })
  await page.goto(origin + '/characters-test')
  const button = name => page.getByRole('button', { name, exact: true })
  const field = name => page.getByLabel(name, { exact: true })
  const dialog = page.getByRole('dialog')
  const state = () => page.evaluate(() => window.castTest.state())
  const scenario = mode => page.evaluate(m => window.castTest.scenario(m), mode)
  const dismissed = () => dialog.waitFor({ state: 'detached' })
  const waitSaved = () => page.waitForFunction(() => !window.castTest.state().protectedDraft)
  const person = page.locator('.cast-person h2')
  const list = page.locator('.cast-list button')
  const row = text => page.locator('.cast-rows li').filter({ hasText: text })
  const widthCheck = async () => {
    const dims = await page.locator('.cast-shell').evaluate(shell => [shell.scrollWidth, innerWidth, shell.scrollHeight, innerHeight])
    assert.ok(dims[0] <= dims[1] + 1 && dims[2] <= dims[3] + 1, 'Viewport overflow ' + dims)
  }
  await person.waitFor()
  await widthCheck()
  await shot('01-profile')
  assert.equal((await state()).targets.length, 5)
  await field('搜索人物').fill('陆沉舟')
  assert.equal(await list.count(), 2)
  await list.last().click()
  assert.equal(await page.locator('.cast-summary').innerText(), '同名的港务局档案员。')
  await field('搜索人物').fill('阿舟')
  assert.equal(await list.count(), 1)
  await list.first().click()
  await field('搜索人物').fill('')
  await button('引用').click()
  await row('第一章').getByRole('button').click()
  assert.equal(await row('旧航图').getByRole('button').isDisabled(), true)
  assert.deepEqual((await state()).locations[0], { projectId: 'harbor', snapshot: 'r1', characterId: 'c1',
    referenceId: 'link-n', type: 'chapter', targetId: 'n1', workId: 'novel' })
  await button('状态变化').click()
  await page.getByText('值守情况', { exact: false }).waitFor()
  assert.match(await page.locator('.cast-rows').innerText(), /封港/)
  pass('Same-name search, aliases, typed chapter navigation and event-backed history')

  await button('关系网').click()
  assert.equal(await page.locator('.cast-neighbor').count(), 4)
  assert.equal(await page.locator('.cast-network path[marker-start][marker-end]').count(), 1)
  assert.match(await row('来信人').innerText(), /陆沉舟 · 3 → 陆沉舟 · 1/)
  await shot('02-network')
  await button('新增关系').click()
  await dialog.getByRole('combobox', { name: '另一位人物', exact: true }).selectOption('c3')
  await field('关系类型').fill('联络人')
  await dialog.getByRole('combobox', { name: '起始事件', exact: true }).selectOption('fog')
  await scenario('before')
  await button('保存').click()
  await page.waitForFunction(() => window.castTest.state().saved === 1)
  assert.ok(await dialog.isVisible() && (await state()).protectedDraft)
  await page.evaluate(() => window.castTest.resume())
  await dismissed()
  assert.equal(await row('联络人').count(), 1)
  await row('联络人').getByRole('button').click()
  await dialog.getByRole('combobox', { name: '结束事件', exact: true }).selectOption('clear')
  await scenario('after')
  await button('确认结束关系').click()
  await page.getByRole('status').filter({ hasText: '回执' }).waitFor()
  assert.equal((await state()).protectedDraft, true)
  await page.evaluate(() => window.castTest.resume())
  await dismissed()
  assert.equal(await row('联络人').count(), 0)
  await field('显示已结束').check()
  assert.match(await row('联络人').innerText(), /封港 至 雾散 · 已结束/)
  assert.equal((await state()).model.relations.length, 6)
  pass('Directed graph, parallel relationships, both acknowledgement orders and preserved end events')

  await button('作品').click()
  await button('加入作品').click()
  await field('本作称谓').fill('陆师傅')
  assert.ok(await dialog.getByRole('combobox', { name: '作品', exact: true }).isDisabled())
  await field('角色功能').fill('引路人')
  await field('目标').fill('把船送到北岸')
  await scenario('lost')
  await button('保存').click()
  await button('重试原命令').waitFor()
  assert.equal((await state()).protectedDraft, true)
  await button('重试原命令').click()
  await dismissed()
  const assigned = await state()
  assert.deepEqual(assigned.log.at(-1), assigned.log.at(-2))
  assert.equal(assigned.saved, 3)
  assert.equal(assigned.cast.find(c => c.id === 'c1').name, '陆师傅')
  assert.equal(assigned.targets.find(c => c.id === 'c1').name, '陆沉舟')
  await field('作品范围').selectOption('film')
  await button('档案').click()
  assert.equal(await person.innerText(), '陆师傅')
  assert.match(await page.locator('.cast-traits').innerText(), /把船送到北岸/)
  await shot('03-work')
  await field('作品范围').selectOption('')
  assert.equal(await person.innerText(), '陆沉舟')
  assert.match(await page.locator('.cast-traits').innerText(), /找回标着旧航线的日志/)
  pass('Lost-reply replay keeps a single work link, scoped name and profile while preserving canonical data')

  await button('作品').click()
  const film = row('末班渡轮')
  await film.getByRole('button', { name: '退出作品' }).click()
  await button('确认退出作品').click()
  await dismissed()
  assert.equal((await state()).cast.find(c => c.id === 'c1'), undefined)
  await film.getByRole('button', { name: '恢复出场' }).click()
  assert.equal(await field('本作称谓').inputValue(), '陆师傅')
  await button('保存').click()
  await dismissed()
  assert.equal((await state()).model.links.length, assigned.model.links.length)
  assert.equal((await state()).cast.find(c => c.id === 'c1').name, '陆师傅')
  pass('Leaving and rejoining keeps the work record, local settings and project identity')

  await button('新建人物').click()
  await field('项目姓名').fill('陈砚')
  await field('别名及称谓').fill('小砚\n砚台')
  const count = (await state()).log.length
  await field('人物简介').focus()
  await field('人物简介').evaluate(el => {
    el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    el.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, ctrlKey: true, code: 'KeyS', key: 's' }))
    el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }))
  })
  assert.equal((await state()).log.length, count)
  await field('人物简介').fill('带着一枚旧钥匙。')
  await scenario('busy')
  await button('保存').click()
  await page.getByRole('alert').waitFor()
  assert.equal(await field('人物简介').inputValue(), '带着一枚旧钥匙。')
  await field('人物简介').fill('带着一枚旧钥匙和船票。')
  await button('保存').click()
  await dismissed()
  await waitSaved()
  assert.equal(await person.innerText(), '陈砚')
  assert.equal((await state()).cast.length, assigned.cast.length)
  await button('编辑项目档案').click()
  await field('服装').fill('红色围巾')
  await scenario('invalid')
  await button('保存').click()
  await button('重试原命令').waitFor()
  assert.equal((await state()).protectedDraft, true)
  await button('重试原命令').click()
  await dismissed()
  assert.match(await page.locator('.cast-traits').innerText(), /红色围巾/)
  pass('Composition protection, refusal and correction, new project-only identity and invalid receipt recovery')

  await page.setViewportSize({ width: 570, height: 525 })
  await page.locator('#root').evaluate(el => { el.dataset.theme = 'light' })
  await field('选择人物').selectOption('c1')
  await widthCheck()
  await button('关系网').click()
  await shot('04-narrow')
  await button('编辑项目档案').click()
  await field('人物简介').fill('不能交给另一个项目')
  await shot('05-form')
  await page.evaluate(() => window.castTest.switch())
  await page.getByRole('alert').waitFor()
  assert.ok(await button('保存').isDisabled())
  assert.equal(await field('人物简介').inputValue(), '不能交给另一个项目')
  await button('查看可复制输入').click()
  assert.match(await field('可复制的人物输入').inputValue(), /人物简介\n不能交给另一个项目/)
  await button('取消').click()
  await button('返回表单').click()
  assert.equal(await field('人物简介').inputValue(), '不能交给另一个项目')
  await button('取消').click()
  await button('确认放弃').click()
  await waitSaved()
  await page.evaluate(() => window.castTest.restore())
  await person.waitFor()
  assert.ok(!(await state()).model.characters.some(c => c.description === '不能交给另一个项目'))
  pass('Narrow viewport, light theme, stale project guard, safe cancellation and explicit discard')
  assert.deepEqual(errors, [])
  pass('No page errors or requests outside the in-memory fixture')
}
try {
  await run()
} catch (error) {
  if (page && !page.isClosed()) await shot('failure').catch(() => {})
  console.error('Browser errors', errors)
  throw error
} finally {
  await browser.close()
}
