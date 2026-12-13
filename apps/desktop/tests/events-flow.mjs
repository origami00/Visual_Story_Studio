// Run from apps/desktop. This isolated browser fixture exercises the production React/Tauri adapter.
// The in-memory command double only supplies synthetic projects, conflicts and lost responses.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'

const graph = {revision: 0, events: [], workLinks: [], relations: []}
const receipts = new Map()
let nextFailure = ''
let readFailure = false
let unknownId
let unknownRetried = false
function invoke(command, payload) {
  if(command==='read_story_usage')return {available:false,projectId:'project-fixture',snapshot:'',revision:0,works:[],nodes:[],characters:[],events:[],eventWorkLinks:[],characterWorkLinks:[],presentations:[],sceneCharacters:[],incidentProfiles:[]}
  if (command === 'read_event_graph') {
    assert.deepEqual(payload, {projectId: 'project-fixture'})
    if (readFailure) throw new Error('READ_FAILED')
    return structuredClone(graph)
  }
  assert.equal(command, 'mutate_event_graph')
  const request = payload.request
  assert.equal(request.projectId, 'project-fixture')
  assert.equal(request.documentId, 'document-fixture')
  const {action, expectedRevision, commandId} = request
  const receipt = receipts.get(commandId)
  if (receipt) {
    assert.deepEqual(request, receipt)
    if (commandId === unknownId) unknownRetried = true
    return structuredClone(graph)
  }
  if (nextFailure === 'denied') { nextFailure = ''; throw new Error('COMMAND_PERMISSION_DENIED') }
  if (expectedRevision !== graph.revision) throw new Error('REVISION_CONFLICT')
  function put(records, value, match) {
    const index = records.findIndex(match)
    if (index === -1) records.push(value)
    else records[index] = value
  }
  switch (action.kind) {
    case 'putEvent':
      put(graph.events, action.event, v => v.id === action.event.id); break
    case 'putRelation':
      assert.notEqual(action.relation.sourceEventId, action.relation.targetEventId)
      put(graph.relations, action.relation, v => v.id === action.relation.id); break
    case 'removeRelation':
      graph.relations = graph.relations.filter(r => r.id !== action.id); break
    case 'putWorkLink':
      put(graph.workLinks, action.link, v => v.eventId === action.link.eventId && v.workId === action.link.workId); break
    case 'removeWorkLink':
      graph.workLinks = graph.workLinks.filter(l => !(l.eventId === action.eventId && l.workId === action.workId)); break
    default: throw new Error('Unexpected action ' + action.kind)
  }
  graph.revision++
  receipts.set(commandId, structuredClone(request))
  if (nextFailure === 'lost') { nextFailure = ''; unknownId = commandId; throw new Error('MIGRATION_COMMIT_UNKNOWN') }
  return structuredClone(graph)
}

const server = await createServer({configFile: false, logLevel: 'error',
  server: {host: '127.0.0.1', port: 0, watch: null},
  plugins: [{name: 'events-test-entry', configureServer(s) {
    s.middlewares.use('/event-test', (_req,res) => {
      res.setHeader('Content-Type','text/html; charset=utf-8')
      res.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/events-fixture.tsx"></script></html>')
    })
  }}]})
let browser
try {
  await server.listen()
  const url = 'http://127.0.0.1:' + server.httpServer.address().port + '/event-test'
  browser = await chromium.launch({executablePath: process.env.CHROMIUM_PATH || '/usr/bin/chromium', headless: true})
  const page = await browser.newPage({viewport: {width: 1180, height: 760}})
  page.setDefaultTimeout(6000)
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.exposeFunction('eventFixtureInvoke', (command, payload) => {
    try { return {result: invoke(command, payload)} } catch (e) { return {error: e.message} }
  })
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {invoke: async (command, payload) => {
      const reply = await window.eventFixtureInvoke(command, payload)
      if (reply.error) throw reply.error
      return reply.result
    }}
  })
  const button = name => page.getByRole('button', {name, exact:true})
  const field = name => page.getByLabel(name, {exact:true})
  const heading = name => page.getByRole('heading', {name, exact:true})
  const dirty = async value => { await page.locator('.studio[data-dirty="' + value + '"]').waitFor() }
  const selected = async title => { await page.locator('.ev-fact').getByRole('heading', {name:title,exact:true}).waitFor() }
  await page.goto(url)
  await heading('创建第一个故事事件').waitFor()
  for (const title of ['远方信号','灯塔熄灭','迟来的回信']) {
    await button('新建事件').click()
    await field('事件名称').fill(title)
    if (title === '远方信号') {
      await field('事件类别').fill('发现')
      await field('叙事功能').fill('伏笔')
      await field('叙事功能').press('Enter')
      await field('叙事功能').fill('激励事件')
      await field('重要性').selectOption('5')
      await field('事实描述').fill('合成样本。\n保留第二行。')
      await dirty(true)
      await field('事实描述').press('Escape')
      await heading('放弃当前编辑？').waitFor()
      await button('继续编辑').click()
      assert.equal(await field('事件名称').inputValue(), title)
      nextFailure = 'denied'
      await button('保存事件').click()
      await page.getByText('项目拒绝写入。请检查项目目录权限后重试。').waitFor()
      assert.equal(graph.events.length, 0)
      await dirty(true)
    }
    await button('保存事件').click()
    await selected(title)
    await dirty(false)
  }
  const [a,b,c] = graph.events
  assert.deepEqual(a.narrativeFunctions, ['伏笔','激励事件'])
  assert.equal(a.eventCategory, '发现')
  assert.equal(a.importance, 5)
  const choose = async title => {
    await page.locator('.ev-list button').filter({has: page.getByText(title,{exact:true})}).click()
    await selected(title)
  }
  async function connect(from,to) {
    await choose(from.title)
    await button('连接事件').click()
    await field('终点事件').selectOption(from.id)
    await button('保存关系').click()
    await page.getByText('请选择两个不同的事件。').waitFor()
    await field('终点事件').selectOption(to.id)
    await button('保存关系').click()
    await button('编辑关系 · ' + from.title + ' → ' + to.title).waitFor()
  }
  await connect(a,b)
  await connect(b,c)
  await connect(c,a)
  assert.equal(graph.relations.length,3)
  await button('全图').click()
  assert.equal(await page.getByRole('button',{name:/^图中事件 · /}).count(),3)
  assert.equal(await page.getByRole('button',{name:/^图中关系 · /}).count(),3)
  await button('图中事件 · ' + b.title).press('Enter')
  await selected(b.title)
  await button('放大全图').click()
  await button('全图适应视口').click()
  await button('图中关系 · ' + c.title + ' → ' + a.title).press('Enter')
  assert.equal(await field('起点事件').inputValue(),c.id)
  assert.equal(await field('终点事件').inputValue(),a.id)
  await button('取消').click()
  await button('图中事件 · ' + c.title).press('Enter')
  await selected(c.title)
  await button('直接关系').click()
  await button('定位事件 · ' + a.title).click()
  await selected(a.title)
  await button('定位事件 · ' + b.title).click()
  await selected(b.title)
  await button('定位事件 · ' + c.title).click()
  await selected(c.title)
  await button('定位事件 · ' + a.title).click()
  await selected(a.title)
  for (const [id,role] of [['work-a','primary'],['work-b','adapted']]) {
    await button('关联作品').click()
    await field('使用作品').selectOption(id)
    await field('使用方式').selectOption(role)
    await field('作品使用说明').fill('合成使用记录 ' + id)
    await button('保存作品使用').click()
    await button('编辑作品使用 · ' + (id === 'work-a' ? '合成作品甲' : '合成作品乙')).waitFor()
  }
  assert.equal(graph.workLinks.length,2)
  assert.equal(graph.events.length,3)
  await field('按使用作品筛选').selectOption('work-b')
  assert.equal(await page.locator('.ev-list button').count(),1)
  await field('搜索事件').fill('无法命中')
  await heading('未找到事件').waitFor()
  await button('清除筛选').click()
  await choose(a.title)
  await button('编辑作品使用 · 合成作品乙').click()
  await button('移除作品使用').click()
  await button('确认移除').click()
  await button('编辑作品使用 · 合成作品乙').waitFor({state:'hidden'})
  assert.equal(graph.workLinks.length,1)
  assert.equal(graph.events.length,3)

  await button('编辑事实').click()
  await field('事实描述').fill('未提交的本地输入')
  graph.events[0] = {...a, description: '磁盘已有其他输入'}
  graph.revision++
  await button('保存事件').click()
  await button('对照最新版本').click()
  await page.getByText('磁盘已有其他输入',{exact:false}).waitFor()
  assert.equal(await field('事实描述').inputValue(),'未提交的本地输入')
  assert.equal(graph.events[0].description,'磁盘已有其他输入')
  await button('以此版本继续编辑').click()
  assert.equal(graph.events[0].description,'磁盘已有其他输入')
  await field('事实描述').fill('保留双方输入')
  nextFailure = 'lost'
  await button('保存事件').click()
  await button('核对并重试').waitFor()
  assert.equal(await field('事实描述').isDisabled(), true)
  const committedRevision = graph.revision
  await dirty(true)
  await button('核对并重试').click()
  await selected(a.title)
  await dirty(false)
  assert.equal(unknownRetried,true)
  assert.equal(graph.revision,committedRevision)
  assert.equal(graph.events[0].description,'保留双方输入')

  await page.reload()
  await selected(a.title)
  await button('编辑关系 · ' + a.title + ' → ' + b.title).click()
  await field('事实依据').selectOption('false')
  await field('关系类型').selectOption('')
  await field('自定义关系类型').fill('干扰')
  await button('保存关系').click()
  await page.getByRole('button',{name:'编辑关系 · ' + a.title + ' → ' + b.title}).waitFor()
  assert.equal(graph.relations[0].isCanonical,false)
  assert.equal(graph.relations[0].relationType,'干扰')
  await button('编辑关系 · ' + a.title + ' → ' + b.title).click()
  await button('移除关系').click()
  await button('继续编辑').click()
  await button('移除关系').click()
  await button('确认移除').click()
  await button('编辑关系 · ' + a.title + ' → ' + b.title).waitFor({state:'hidden'})
  assert.equal(graph.relations.length,2)
  readFailure = true
  await button('刷新事件网络').click()
  await button('重试读取').waitFor()
  assert.equal(await button('编辑事实').isDisabled(),true)
  readFailure = false
  await button('重试读取').click()
  await button('重试读取').waitFor({state:'hidden'})
  await button('编辑事实').click()
  await field('事件名称').fill('会被放弃')
  await button('取消').click()
  await button('放弃更改').click()
  await selected(a.title)
  assert.equal(graph.events[0].title,a.title)
  await page.setViewportSize({width: 390, height: 640})
  await field('当前事件').selectOption(c.id)
  await selected(c.title)
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),true)
  await button('编辑事实').click()
  await field('事件名称').fill('窄屏合成回信')
  await button('保存事件').click()
  await selected('窄屏合成回信')
  await button('关闭故事事件').click()
  await button('打开事件编辑器').click()
  await field('当前事件').selectOption(c.id)
  await selected('窄屏合成回信')
  assert.deepEqual(await page.evaluate(() => [localStorage.length, sessionStorage.length]),[0,0])
  assert.deepEqual(errors,[])
  console.log('PASS Chromium event editing, directed cycle, cross-work use, remove, filtering, guards, conflict comparison, receipt retry, read failure, reopen and narrow viewport')
} finally {
  if (browser) await browser.close()
  await server.close()
}
