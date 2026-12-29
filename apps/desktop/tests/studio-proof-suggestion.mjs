// Review is read-only until the author explicitly accepts the editable note.
// All document, annotation and revision data live in the temporary SQLite project.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { runStudio } from './studio-native.mjs'

await runStudio(async ({page,open,request,commands})=>{
  const area=page.getByRole('textbox',{name:'正文',exact:true})
  const button=name=>page.getByRole('button',{name,exact:true})
  const dialog=name=>page.getByRole('dialog',{name,exact:true})
  const proof=dialog('文稿校对')
  const marks=dialog('书签与批注')
  const [{id:projectId}]=(await request('list_projects',{})).value
  const call=async (name,args={})=>{
    const response=await request(name,{projectId,...args})
    assert.equal(response.error,undefined,name)
    return response.value
  }
  const documentId=await page.getByLabel('当前作品',{exact:true}).inputValue()
  const work=async()=> (await call('refresh_project')).works.find(w=>w.documentId===documentId)
  const original=await work()
  const sentence='最后一盏信号灯熄灭了。'
  await area.fill('远处的雾散了。\n'+sentence)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  const next=await call('edit_chapters',{documentId,chapterId:await area.getAttribute('data-document'),
    action:{kind:'create',title:original.chapters[0].title},expectedRevision:(await work()).revision,commandId:randomUUID()})
  const second=next.selectedId
  const text='　　'+sentence+'\n船已经离岸。'
  const revision=await call('save_document',{request:{projectId,documentId,chapterId:second,
    expectedRevision:next.work.revision,text,commandId:randomUUID()}})
  await open()
  const entries=()=>call('list_annotations',{documentId,workId:original.id,expectedRevision:revision})
  const readSuggestion=async()=>{
    await proof.getByRole('combobox',{name:'校对范围'}).selectOption(second)
    await proof.getByRole('combobox',{name:'校对类别'}).selectOption('duplicate')
    await proof.getByText('1 处待核对').waitFor()
    await button('写修改建议').click()
    await marks.waitFor()
    const box=marks.getByRole('textbox',{name:'批注内容',exact:true})
    assert.match(await box.inputValue(),/完全相同/)
    assert.equal(await marks.locator('blockquote').textContent(),sentence)
    assert.equal(await marks.getByLabel('批注类别',{exact:true}).inputValue(),'revision_request')
    assert.equal(await area.getAttribute('data-document'),second)
    assert.equal(await entries().then(rows=>rows.length),0)
    return box
  }
  await button('文稿').click()
  await page.getByRole('menuitem',{name:'文稿校对'}).click()
  await readSuggestion()
  await page.evaluate(()=>window.synthetic.close())
  await page.getByText('请先完成当前操作或关闭对话框，再退出。').waitFor()
  assert.equal(await page.evaluate(()=>window.synthetic.closed),false)
  await marks.getByRole('button',{name:'取消',exact:true}).click()
  await button('放弃修改').click()
  await button('关闭书签与批注').click()
  assert.equal(commands.filter(c=>c==='change_annotation').length,0)
  await button('继续校对').click()
  const box=await readSuggestion()
  const body='上一章已写熄灯。请核对是否保留这个回声。'
  await box.fill(body)
  await button('保存批注').click()
  await marks.getByText('已添加批注',{exact:true}).waitFor()
  const annotations=await entries()
  assert.equal(annotations.length,1)
  const note=annotations[0]
  assert.deepEqual([note.chapterId,note.quote,note.start,note.body,note.kind,note.status],
    [second,sentence,2,body,'revision_request','open'])
  await button('未处理 1').click()
  await button('标为解决').click()
  await marks.getByText('当前筛选下的批注已全部解决').waitFor()
  await button('查看已解决批注').click()
  await button('定位原文').click()
  await marks.waitFor({state:'detached'})
  await page.waitForFunction(sentence=>{
    const a=document.activeElement
    return a?.matches('textarea.prose') && a.value.slice(a.selectionStart,a.selectionEnd)===sentence
  },sentence)
  await page.evaluate(()=>window.synthetic.close())
  await page.waitForFunction(()=>window.synthetic.closed)
  await open()
  assert.equal((await work()).revision,revision)
  assert.equal((await work()).chapters[1].text,text)
  const [saved]=await entries()
  assert.deepEqual([saved.id,saved.body,saved.status,saved.version],[note.id,body,'resolved',note.version+1])
  assert.equal(commands.filter(c=>c==='change_annotation').length,2)
  assert.equal(await button('继续校对').count(),0)
  assert.equal(await page.evaluate(body=>JSON.stringify(localStorage).includes(body),body),false)
  console.log('Passed cross-chapter finding, editable draft, dismissal, close protection, one save, review and exact reopened anchor')
},{timeoutMs:16000})
