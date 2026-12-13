// Synthetic Chromium + actual Rust/SQLite; never edits or relaxes D10 evidence.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {runStudio} from './studio-native.mjs'
let firstHistory=true,resolveFirstHistory,testingStale=false
const firstReply=new Promise(resolve=>{resolveFirstHistory=resolve})
await runStudio(async({page,open,request})=>{
  const button=name=>page.getByRole('button',{name,exact:true}),click=name=>button(name).click()
  const field=name=>page.getByRole('textbox',{name,exact:true}),body=()=>field('变体正文')
  const initial='A初稿原文\n🌊',latest='A切换主稿前的保存正文\n🎬',primary='B独立主稿必须保全\n🌊'
  const waitText=expected=>page.waitForFunction(text=>document.querySelector('textarea[aria-label="变体正文"]')?.value===text,expected)
  const show=async()=>{await click('文稿');await page.getByRole('menuitem',{name:'正文变体',exact:true}).click();await page.getByLabel('故事节点').selectOption({label:'站台'})}
  const save=async text=>{await body().fill(text);await click('保存正文');await page.getByText('已保存',{exact:true}).waitFor()}
  const inspect=async(command,args)=>{const reply=await request(command,args);assert.equal(reply.error,undefined,`${command} must succeed`);return reply.value}
  await page.locator('textarea.prose').fill('独立文稿不得被变体恢复覆盖。')
  await page.getByTestId('open-story').click();await click('选择模板');await click('创建并使用模板')
  for(const [i,name] of ['第一幕','出发','站台'].entries()){
    await click(i?'新建子节点':'新建根节点');await field('节点名称').fill(name);await click('保存节点');await page.locator('.node-choice').filter({hasText:name}).waitFor()
  }
  await click('关闭');await show();await click('新建变体');await field('变体名称').fill('A');await click('创建')
  await save(initial);await save(latest);await click('设为主正文');await button('A · 主正文').waitFor()
  await click('复制为派生稿');await field('变体名称').fill('B');await click('创建');await save(primary)
  await click('设为主正文');await button('B · 主正文').waitFor()
  await click('返回作品');await open();await show();await waitText(primary)
  assert.equal(await button('B · 主正文').getAttribute('aria-pressed'),'true')
  await click('A');await waitText(latest);await click('正文历史')
  const reply=await firstReply
  assert.equal(reply.error,undefined,'Switching primary A -> B must retain readable D10 history for A; HISTORY_INVALID is a release blocker')
  const before=reply.value;assert.ok(Array.isArray(before)&&before.length>=4)
  const old=before.find(v=>v.snapshot.text===initial);assert.ok(old,'Original source must still be available')
  const identity=old.snapshot,scope={projectId:identity.projectId,workId:identity.workId,variantId:identity.id}
  await click(`第 ${old.number} 次记录 · 保存`);assert.equal(await page.locator('.variant-history pre').textContent(),initial)
  await click('恢复此版本正文');await waitText(initial);await page.getByText('已保存',{exact:true}).waitFor()
  const after=await inspect('variant_history',scope);assert.equal(after.length,before.length+2,'Restore must append pre/post records')
  for(const version of before)assert.deepEqual(after.find(v=>v.id===version.id),version,'Existing history projection must be unchanged')
  const catalog=await inspect('list_variants',{projectId:scope.projectId,workId:scope.workId})
  const variants=catalog.nodes.flatMap(n=>n.variants),a=variants.find(v=>v.id===identity.id),b=variants.find(v=>v.name==='B')
  assert.equal(a.text,initial);assert.equal(a.isPrimary,false);assert.equal(b.isPrimary,true);assert.equal(b.text,primary)
  // A newer native save must defeat an older, already open restore preview.
  await click('正文历史');const newer=after.find(v=>v.snapshot.text===latest);assert.ok(newer)
  await click(`第 ${newer.number} 次记录 · ${newer.kind==='manual'?'保存':newer.kind==='pre_restore'?'恢复前':'历史记录'}`)
  const external='另一窗口已保存的更新A\n🎬'
  await inspect('save_variant',{request:{projectId:a.projectId,workId:a.workId,nodeId:a.nodeId,variantId:a.id,expectedRevision:a.revision,expectedBlockRevision:a.blockRevision,text:external,copyOnWrite:false,restoreRevisionId:null,commandId:randomUUID()}})
  testingStale=true;await click('恢复此版本正文');await page.getByRole('alert').waitFor()
  const fresh=await inspect('list_variants',{projectId:scope.projectId,workId:scope.workId}),current=fresh.nodes.flatMap(n=>n.variants)
  assert.equal(current.find(v=>v.id===a.id).text,external,'Stale restore must not replace newer stored body')
  assert.equal(current.find(v=>v.id===b.id).text,primary);assert.equal(current.find(v=>v.id===b.id).isPrimary,true)
  const retained=await inspect('variant_history',scope)
  assert.equal(retained.length,after.length+1,'Stale restore must append nothing')
  console.log('PASS primary-history: B selection/body reopened; A history retained; restore appended; stale restore and B primary protected')
},{timeoutMs:20000,
  expectedError:(command,error)=>(firstHistory&&command==='variant_history'&&error==='HISTORY_INVALID')||(testingStale&&['stage_creative_draft','save_variant'].includes(command)&&error==='REVISION_CONFLICT'),
  afterReply:(command,data)=>{if(firstHistory&&command==='variant_history'){firstHistory=false;resolveFirstHistory(data)}}})
