import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page, open, commands}) => {
  const button = name => page.getByRole('button', {name, exact: true})
  const trace = page.getByRole('region', {name: '关系路径', exact: true})
  const field = name => trace.getByLabel(name, {exact: true})
  const record = id => trace.locator('[data-path-relation-id="' + id + '"]')
  const ids = await page.evaluate(async () => {
    const invoke = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args)
    const [{id: projectId}] = await invoke('list_projects', {})
    const directory = await invoke('worldbook_directory', {projectId})
    const documentId = directory.targets.find(t => t.type === 'document').id
    let graph = await invoke('read_event_graph', {projectId})
    const mutate = async action => {
      graph = await invoke('mutate_event_graph', {request: {projectId, documentId, commandId: crypto.randomUUID(),
        expectedRevision: graph.revision, action}})
    }
    const makeEvent = async title => {
      const id = crypto.randomUUID()
      await mutate({kind: 'putEvent', event: {id, title, eventCategory: '交班', narrativeFunctions: [],
        importance: 2, description: ''}})
      return id
    }
    const makeRelation = async (sourceEventId, targetEventId, relationType, isCanonical, description) => {
      const id = crypto.randomUUID()
      await mutate({kind: 'putRelation', relation: {id, sourceEventId, targetEventId, relationType, isCanonical, description}})
      return id
    }
    const a = await makeEvent('轮值换签'), b = await makeEvent('潮钟停摆'), c = await makeEvent('改走栈桥')
    const twin = await makeEvent('潮钟停摆')
    const ab = await makeRelation(a,b,'causes',true,'停钟记入交接表。')
    const parallel = await makeRelation(a,b,'reveals',true,'修理员看见交班印。')
    const bc = await makeRelation(b,c,'enables',true,'封钟后栈桥开放。')
    const ca = await makeRelation(c,a,'motivates',true,'绕行后需要追加轮值。')
    const guess = await makeRelation(a,c,'旁证',false,'未核对的便笺。')
    let last = a, lastRelation
    const longPathLength = 25
    for (let i = 1; i <= longPathLength; ++i) {
      const next = await makeEvent('传递巡牌 ' + i)
      lastRelation = await makeRelation(last,next,'巡牌移交',true,'登记第 ' + i + ' 次交接。')
      last = next
    }
    return {projectId, documentId, a, b, c, twin, ab, parallel, bc, ca, guess, last, lastRelation, longPathLength}
  })
  async function show() {
    await button('故事').click()
    await page.getByRole('menuitem',{name:'故事事件与因果网络',exact:true}).click()
    await page.locator('.ev-list button').filter({hasText:'轮值换签'}).click()
    await button('关系路径').click()
    await field('路径终点').selectOption(ids.c)
  }
  await show()
  await record(ids.bc).waitFor()
  assert.equal(await trace.locator('li').count(),2)
  assert.equal(await record(ids.parallel).count(),1)
  assert.equal(await record(ids.guess).count(),0)
  await field('路径终点').selectOption(ids.twin)
  await trace.getByText(/未找到已登记/).waitFor()
  await field('路径终点').selectOption(ids.a)
  await trace.getByText(/返回当前事件.*3 步/).waitFor()
  assert.equal(await record(ids.ca).count(),1)
  await field('路径终点').selectOption(ids.c)
  await field('追踪方向').selectOption('to')
  await record(ids.ca).waitFor()
  assert.equal(await trace.locator('li').count(),1)
  await field('追踪方向').selectOption('from')
  await field('包含推测关系').check()
  await record(ids.guess).getByText('推测关系',{exact:true}).waitFor()
  assert.equal(await trace.locator('li').count(),1)
  await field('路径关系类型').selectOption('旁证')
  await field('包含推测关系').uncheck()
  await trace.getByText(/未找到已登记/).waitFor()
  await field('路径关系类型').selectOption('')
  await record(ids.parallel).getByRole('button',{name:'查看关系记录'}).click()
  const edit = page.getByRole('dialog',{name:'编辑关系',exact:true})
  assert.equal(await edit.getByLabel('关系类型',{exact:true}).inputValue(),'reveals')
  assert.equal(await edit.getByLabel('起点事件',{exact:true}).inputValue(),ids.a)
  assert.equal(await edit.getByLabel('终点事件',{exact:true}).inputValue(),ids.b)
  await edit.getByLabel('关系说明',{exact:true}).fill('交班印和钟台簿一致。')
  await edit.getByRole('button',{name:'保存关系'}).click()
  await record(ids.parallel).getByText('交班印和钟台簿一致。').waitFor()
  await open()
  await show()
  await record(ids.parallel).getByText('交班印和钟台簿一致。').waitFor()
  await page.evaluate(async ({projectId,documentId,bc}) => {
    const invoke = (cmd,args) => window.__TAURI_INTERNALS__.invoke(cmd,args)
    const graph = await invoke('read_event_graph',{projectId})
    await invoke('mutate_event_graph',{request:{projectId,documentId,expectedRevision:graph.revision,commandId:crypto.randomUUID(),
      action:{kind:'removeRelation',id:bc}}})
  },ids)
  await record(ids.bc).getByRole('button',{name:'查看关系记录'}).click()
  await trace.getByRole('alert').filter({hasText:/事件网络已变化/}).waitFor()
  await trace.getByText(/未找到已登记/).waitFor()
  assert.equal(await edit.count(),0)
  await open()
  await show()
  await trace.getByText(/未找到已登记/).waitFor()
  await field('包含推测关系').check()
  await record(ids.guess).waitFor()
  await field('路径终点').selectOption(ids.last)
  assert.equal(await trace.locator('li').count(),24)
  await trace.getByRole('button',{name:'下一页'}).click()
  await record(ids.lastRelation).getByText('登记第 25 次交接。').waitFor()
  assert.equal(await trace.locator('li').count(),1)
  assert.equal(await trace.locator('ol').getAttribute('start'),'25')
  await trace.getByRole('button',{name:'上一页'}).click()
  assert.equal(await trace.locator('ol').getAttribute('start'),'1')
  assert.equal(commands.filter(c => c === 'mutate_event_graph').length,11+2*ids.longPathLength)
},{timeoutMs:20000})
