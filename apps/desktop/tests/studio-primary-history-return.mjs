// Independent release review: returning the primary role must not turn a text
// restore or an obsolete receipt into permission to change another variant.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,request})=>{
  const button=name=>page.getByRole('button',{name,exact:true}),click=name=>button(name).click()
  const field=name=>page.getByRole('textbox',{name,exact:true}),body=()=>field('变体正文')
  const textA='A原主稿必须保全\n🌊',textB='B曾为主稿的保存正文\n🎬',editedB='B退回普通稿后的修改\n🌊'
  const waitText=text=>page.waitForFunction(value=>document.querySelector('textarea[aria-label="变体正文"]')?.value===value,text)
  const show=async()=>{await click('文稿');await page.getByRole('menuitem',{name:'正文变体',exact:true}).click();await page.getByLabel('故事节点').selectOption({label:'站台'})}
  const save=async text=>{await body().fill(text);await click('保存正文');await page.getByText('已保存',{exact:true}).waitFor()}
  const inspect=async(command,args)=>{const result=await request(command,args);assert.equal(result.error,undefined,command);return result.value}
  await page.evaluate(()=>{const send=window.testCommand;window.primaryReviewRequests=[];window.testCommand=(command,args)=>{if(command==='set_primary_variant')window.primaryReviewRequests.push(structuredClone(args.request));return send(command,args)}})
  await page.locator('textarea.prose').fill('独立文稿的已保存内容。')
  await page.getByTestId('open-story').click();await click('选择模板');await click('创建并使用模板')
  for(const [i,name] of ['第一幕','出发','站台'].entries()){
    await click(i?'新建子节点':'新建根节点');await field('节点名称').fill(name);await click('保存节点');await page.locator('.node-choice').filter({hasText:name}).waitFor()
  }
  await click('关闭');await show();await click('新建变体');await field('变体名称').fill('A');await click('创建');await save(textA)
  await click('设为主正文');await button('A · 主正文').waitFor();await click('复制为派生稿');await field('变体名称').fill('B');await click('创建');await save(textB)
  await click('设为主正文');await button('B · 主正文').waitFor()
  const stale=await page.evaluate(()=>window.primaryReviewRequests[1]);assert.ok(stale)
  const scope={projectId:stale.projectId,workId:stale.workId}
  await inspect('variant_history',{...scope,variantId:stale.previousPrimaryId})
  // Return the primary role, then edit the demoted body independently.
  await click('A');await waitText(textA);await click('设为主正文');await button('A · 主正文').waitFor()
  const before=await inspect('list_variants',scope)
  const replay=await request('set_primary_variant',{request:stale});assert.equal(replay.error,'REVISION_CONFLICT')
  assert.deepEqual(await inspect('list_variants',scope),before,'Obsolete primary receipt must not alter either role or body')
  await click('B');await waitText(textB);await save(editedB)
  const versions=await inspect('variant_history',{...scope,variantId:stale.variantId})
  const formerPrimary=versions.find(v=>v.snapshot.isPrimary&&v.snapshot.text===textB);assert.ok(formerPrimary,'The old primary snapshot must remain readable after A -> B -> A')
  await click('正文历史');await click(`第 ${formerPrimary.number} 次记录 · 保存`)
  await click('恢复此版本正文');await waitText(textB);await page.getByText('已保存',{exact:true}).waitFor()
  const after=await inspect('variant_history',{...scope,variantId:stale.variantId})
  assert.equal(after.length,versions.length+2)
  for(const version of versions)assert.deepEqual(after.find(v=>v.id===version.id),version)
  const catalog=await inspect('list_variants',scope),all=catalog.nodes.flatMap(n=>n.variants)
  const a=all.find(v=>v.id===stale.previousPrimaryId),b=all.find(v=>v.id===stale.variantId)
  assert.equal(a.isPrimary,true);assert.equal(a.text,textA)
  assert.equal(b.isPrimary,false,'Restoring a snapshot with isPrimary=true must restore body only');assert.equal(b.text,textB)
  await inspect('variant_history',{...scope,variantId:a.id})
  await click('返回作品');assert.equal(await page.locator('textarea.prose').inputValue(),'独立文稿的已保存内容。')
  await open();await show();await waitText(textA);assert.equal(await button('A · 主正文').getAttribute('aria-pressed'),'true')
  await click('B');await waitText(textB)
  console.log('PASS primary-history-return: A -> B -> A, stale primary replay rejected, old primary text restored without role takeover, immutable history and reopen preserved')
},{timeoutMs:20000})
