import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,request})=>{
 const projectId=(await request('list_projects',{})).value[0].id
 const call=async(command,args={})=>{const reply=await request(command,{projectId,...args});assert.ok(!reply.error,JSON.stringify(reply));return reply.value}
 const project=await call('refresh_project'),work=project.works[0]
 let view=await call('structure_read',{workId:work.id})
 const edit=async action=>view=await call('structure_edit',{request:{workId:work.id,expectedRevision:view.revision,commandId:randomUUID(),action}})
 await edit({kind:'createTemplate',name:'合成定位结构',description:'',levels:['幕','场']})
 const level=view.templates.find(t=>t.id===view.templateId).levels[0].id
 await edit({kind:'create',parentId:null,levelId:level,data:{title:'合成定位节点',summary:'',notes:'🌊开始\r\n节点精确定位片段。',attributes:{}}})
 const id=view.selectedId
 await page.getByRole('button',{name:'视图',exact:true}).click();await page.getByRole('menuitem',{name:'项目搜索与引用',exact:true}).click()
 await page.getByLabel('查找文字',{exact:true}).fill('节点精确定位片段');await page.getByLabel('类型',{exact:true}).selectOption('storyNode');await page.getByRole('button',{name:'搜索',exact:true}).click()
 await page.getByRole('list',{name:'搜索结果'}).getByRole('button').filter({hasText:'故事骨架 · 合成定位节点'}).click();await page.getByRole('button',{name:'打开准确命中',exact:true}).click()
 await page.waitForFunction(id=>document.querySelector('[data-search-located]')?.closest('[data-entity-id]')?.getAttribute('data-entity-id')===id,id)
 assert.equal(await page.evaluate(()=>window.getSelection()?.toString()),'节点精确定位片段')
 await page.keyboard.press('Escape');await page.locator('dialog[open]').waitFor({state:'detached'});await open()
 const actual=await call('structure_read',{workId:work.id});assert.equal(actual.nodes.find(n=>n.id===id).notes,'🌊开始\r\n节点精确定位片段。')
 await page.getByRole('button',{name:'帮助',exact:true}).click();await page.getByRole('menuitem',{name:'搜索命令',exact:true}).click();await page.getByLabel('查找命令',{exact:true}).fill('跨作品与世界关系检索');await page.getByRole('option',{name:'跨作品与世界关系检索',exact:true}).click();await page.getByRole('dialog',{name:'跨作品与世界关系检索',exact:true}).waitFor();await page.getByRole('button',{name:'关闭搜索',exact:true}).click();await page.locator('dialog[open]').waitFor({state:'detached'})
 console.log('PASS command palette and Studio story-node identity, native primary document fence, mixed-newline UTF-16 field selection and database reopen')
},{startupTimeoutMs:900000,timeoutMs:30000})
