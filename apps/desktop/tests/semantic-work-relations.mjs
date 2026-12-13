import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,request,open})=>{
  const native=async(command,args)=>{
    const reply=await request(command,args)
    assert.equal(reply.error,undefined)
    return reply.value
  }
  const [{id:projectId}]=await native('list_projects',{})
  const directory=await native('worldbook_directory',{projectId})
  const doc=directory.targets.find(t=>t.type==='document')
  const scope={projectId,documentId:doc.id}
  const read=()=>native('work_relation_directory',scope)
  async function edit(edit){
    const d=await read()
    return native('mutate_work_relation',{request:{...scope,expectedSnapshot:d.snapshot,commandId:randomUUID(),edit}})
  }
  const {works}=await read()
  const source=works.find(w=>w.id===doc.workId)
  const target=works.find(w=>w.id!==source.id&&!w.archived)
  const fields={relationType:'港记互证',description:'作者登记两书共用潮尺。'}
  const {id}=await edit({kind:'create',source:source.id,target:target.id,fields})
  const title='跨作品与世界关系检索'
  const panel=page.getByRole('dialog',{name:title,exact:true})
  const button=name=>page.getByRole('button',{name,exact:true})
  const results=panel.getByRole('list',{name:'搜索结果'})
  const hitPath=panel.getByLabel('匹配路径',{exact:true})
  async function show(){
    await button('视图').click()
    await page.getByRole('menuitem',{name:title,exact:true}).click()
    await panel.waitFor()
  }
  async function search(text,filter=''){
    await panel.getByLabel('查找文字',{exact:true}).fill(text)
    await panel.getByLabel('作品',{exact:true}).selectOption(filter)
    await panel.getByLabel('类型',{exact:true}).selectOption('work')
    await button('搜索').click()
    await results.waitFor()
  }
  async function path(text,destination,label){
    await search(text)
    await results.getByRole('button').filter({hasText:'作品 · '+destination.title}).filter({hasText:label}).click()
    await hitPath.getByText(label+' → '+destination.title,{exact:true}).waitFor()
    await hitPath.getByText('查看作品关系记录',{exact:true}).click()
    await hitPath.getByText(source.title+' → '+target.title,{exact:true}).waitFor()
    await hitPath.getByText(id,{exact:true}).waitFor()
    assert.match(await hitPath.innerText(),/港记互证/)
  }
  await show()
  await search(source.title,source.id)
  assert.equal(await results.getByRole('button').filter({hasText:'作品 · '+target.title}).count(),0)
  await path(source.title,target,'作品关系（出向）')
  await hitPath.getByText('港记互证 · 第 1 版 · 作者登记两书共用潮尺。',{exact:true}).waitFor()
  // The selection remains on the old snapshot while another native edit retires and restores the same record.
  await edit({kind:'retire',id})
  await edit({kind:'restore',id})
  await button('打开关系目标').click()
  await panel.getByRole('alert').waitFor()
  assert.match(await panel.getByRole('alert').innerText(),/重新搜索/)
  await path(source.title,target,'作品关系（出向）')
  await hitPath.getByText('港记互证 · 第 3 版 · 作者登记两书共用潮尺。',{exact:true}).waitFor()
  await button('打开第 1 步目标').click()
  await page.locator('.work-center [data-work-id="'+target.id+'"][aria-current="true"]').waitFor()
  await open()
  await show()
  await path(target.title,source,'作品关系（入向）')
  await button('打开关系目标').click()
  await page.locator('.work-center [data-work-id="'+source.id+'"][aria-current="true"]').waitFor()
},{testName:'timelines::proof_tests::chromium_transport',expectedError:(command,error)=>command==='project_search_resolve'&&error==='SEARCH_STALE',timeoutMs:16000})
