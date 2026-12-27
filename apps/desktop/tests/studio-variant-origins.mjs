import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'
await runStudio(async({page,open,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true}),click=name=>button(name).click(),body=()=>page.getByRole('textbox',{name:'变体正文',exact:true})
  const origin=page.getByRole('region',{name:'精确派生来源',exact:true})
  async function historyId() {
    const details = origin.locator('details')
    if (!await details.evaluate(el => el.open)) await details.locator('summary').click()
    const id = await details.locator('dt').filter({ hasText: '来源历史' }).locator('xpath=following-sibling::dd[1]').innerText()
    assert.match(id, /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/)
    return id
  }
  const left=page.getByTestId('history-compare-left'),right=page.getByTestId('history-compare-right')
  const choose=async(name,text)=>{await click(name);await page.waitForFunction(expected=>document.querySelector('textarea[aria-label="变体正文"]')?.value===expected,text)}
  const show=async()=>{await click('文稿');await page.getByRole('menuitem',{name:'正文变体',exact:true}).click();await page.getByLabel('故事节点').selectOption({label:'跨章派生'});await choose('翻译D','D磁盘终稿\n🎬')}
  const exactA=async()=>{await click('派生谱系与对照');await page.getByRole('button',{name:/^3 级来源：原稿A/}).click();await click('定位精确派生来源');await page.locator('.origin-verified').waitFor()}
  await page.locator('textarea.prose').fill('独立文稿不得被来源对照替换。')
  await show();await body().fill('D用户保存终稿\n🎬🌊');await click('保存正文');await button('保存正文').waitFor({state:'visible'});await page.getByText('已保存',{exact:true}).waitFor()
  await body().fill('D未保存输入保持原样')
  await exactA();assert.match(await page.locator('.origin-verified').innerText(),/历史第 2 条 · 来源修订 2 \/ 正文 2/)
  await left.waitFor();assert.match(await left.innerText(),/派生前原稿/);assert.ok(!(await left.innerText()).includes('后来保存'))
  assert.match(await right.innerText(),/D用户保存终稿/);assert.ok(!(await right.innerText()).includes('未保存'))
  const sourceHistory=await historyId()
  await page.getByRole('button',{name:'下一处差异',exact:true}).click();await right.press('F7')
  if(process.env.VSS_ORIGINS_SCREENSHOT)await page.screenshot({path:process.env.VSS_ORIGINS_SCREENSHOT})
  await page.evaluate(()=>{window.originSend=window.testCommand;window.testCommand=(command,args)=>command==='variant_origin'?Promise.resolve({value:{status:'unavailable',reason:'invalidEvidence'}}):window.originSend(command,args)})
  await click('重新核验来源');await page.getByText(/精确来源不可用：来源证据/).waitFor();assert.equal(await page.getByTestId('history-compare').count(),0)
  await page.evaluate(()=>{window.testCommand=window.originSend});await click('重新核验来源');await page.locator('.origin-verified').waitFor();assert.equal(await historyId(),sourceHistory)
  await click('返回变体编辑');assert.equal(await body().inputValue(),'D未保存输入保持原样');await body().fill('D用户保存终稿\n🎬🌊')
  assert.equal(await button('保存正文').isDisabled(),true,'undo restores the exact confirmed CRLF body')
  assert.equal(commands.filter(cmd=>cmd==='save_variant').length,1)
  await page.getByLabel('故事节点').selectOption({label:'原作章'});await choose('原稿A','原稿后来保存\n🌊新开篇')
  await body().fill('原稿再次保存\n🌊不可冒充派生时原文');await click('保存正文');await page.getByText('已保存',{exact:true}).waitFor()
  await choose('分叉稿','原稿后来保存\n🌊新开篇');await click('派生谱系与对照');await click('定位精确派生来源');await page.locator('.origin-verified').waitFor()
  await left.waitFor();assert.match(await left.innerText(),/原稿后来保存/);assert.ok(!(await left.innerText()).includes('再次保存'))
  assert.notEqual(await historyId(),sourceHistory)
  await click('返回变体编辑');await page.getByLabel('故事节点').selectOption({label:'跨章派生'});await choose('缺证派生','原稿后来保存\n🌊新开篇')
  await click('派生谱系与对照');await click('定位精确派生来源');await page.getByText(/精确来源不可用：所选派生或通往当前稿/).waitFor();assert.equal(await page.getByTestId('history-compare').count(),0)
  await click('返回变体编辑');await choose('翻译D','D用户保存终稿\n🎬🌊');await click('返回作品');assert.equal(await page.locator('textarea.prose').inputValue(),'独立文稿不得被来源对照替换。')
  await open();await click('文稿');await page.getByRole('menuitem',{name:'正文变体',exact:true}).click();await page.getByLabel('故事节点').selectOption({label:'跨章派生'});await choose('翻译D','D用户保存终稿\n🎬🌊')
  await exactA();await left.waitFor();assert.match(await left.innerText(),/派生前原稿/);assert.equal(await historyId(),sourceHistory)
  assert.ok(commands.filter(c=>c==='variant_origin').length>=5)
  console.log('variant-origins: exact cross-chapter source, fork revisions, later edits, unavailable evidence clears old diff, draft preservation and real reopen passed')
},{testName:'variants::origins::tests::chromium_transport',timeoutMs:20000})
