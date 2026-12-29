import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

const intake = /\/ImportDialog(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
const help = /\/Help(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u

await runStudio(async({page,open,commands,request})=>{
  const area=page.locator('textarea.prose')
  const role=(kind,name)=>page.getByRole(kind,{name,exact:true})
  const button=name=>role('button',name)
  const start=async()=>{
    await button('文件').click()
    await role('menuitem','导入文稿').click()
  }
  const idle=()=>page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
  const resources=()=>page.evaluate(()=>performance.getEntriesByType('resource').map(e=>e.name))
  assert.ok(!(await resources()).some(url=>intake.test(url)||help.test(url)))
  const old='这段文字不能被失效的工具替换。'
  await area.fill(old)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  await area.evaluate(el=>el.setSelectionRange(1,6,'backward'))
  const fail=route=>route.abort('failed')
  await page.route(intake,fail)
  await page.route(help,fail)
  await start()
  await page.getByRole('alert').filter({hasText:'未能加载「导入文稿」'}).waitFor()
  await button('返回写作区').click()
  await area.press('F1')
  await page.getByRole('alert').filter({hasText:'未能加载帮助'}).waitFor()
  await page.keyboard.press('Escape')
  await idle()
  assert.equal(await area.inputValue(),old)
  assert.deepEqual(await area.evaluate(el=>[el.selectionStart,el.selectionEnd,el.selectionDirection]),[1,6,'backward'])
  await page.unroute(intake,fail)
  await page.unroute(help,fail)

  await open()
  let release
  const delayed=new Promise(resolve=>release=resolve)
  const delay=async route=>{await delayed;await route.continue()}
  await page.route(intake,delay)
  await start()
  await role('dialog','正在打开工具').waitFor()
  try {
    const received=page.waitForResponse(intake)
    await button('取消').click()
    release()
    await received
  } finally {release()}
  await page.unroute(intake,delay)
  await idle()
  assert.equal(await page.locator('dialog[open]').count(),0)
  assert.equal(await area.inputValue(),old)
  await area.press('F1')
  await role('dialog','操作与快捷键').getByText('文件 → 导入文稿',{exact:true}).waitFor()
  await page.keyboard.press('Escape')
  await start()
  await button('选择文件').waitFor()
  await page.evaluate(()=>{
    const send=window.testCommand
    window.testCommand=async(cmd,args)=>{
      if(cmd!=='choose_manuscript_source')return send(cmd,args)
      const text='a'.repeat(8*1024*1024-8)+'稿尾\r\n'
      return {value:{fileName:'长章.txt',bytes:new TextEncoder().encode(text).length,encoding:'UTF-8',text}}
    }
  })
  await button('选择文件').click()
  await button('末尾').click()
  const sample=role('region','本章正文预览')
  assert.ok((await sample.textContent()).endsWith('稿尾\n'))
  assert.ok((await sample.textContent()).length<1700)
  await button('导入为新作品').click()
  await role('dialog','确认导入').getByText(/项目搜索会跳过/).waitFor()
  await button('返回核对').click()
  await button('取消').click()
  await button('放弃导入').click()
  const [{id:projectId}]=(await request('list_projects',{})).value
  const data=await request('refresh_project',{projectId})
  assert.equal(data.value.works.length,1)
  assert.equal(data.value.works[0].chapters[0].text,old)
  assert.equal(await area.inputValue(),old)
  assert.ok(!commands.includes('import_manuscript'))
  console.log('PASS unavailable help and import, late chunk cancellation, bounded 8 MiB preview and search-size warning')
},{timeoutMs:20000})
