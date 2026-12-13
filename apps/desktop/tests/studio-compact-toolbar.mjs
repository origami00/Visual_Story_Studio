// Real Studio and Rust/SQLite, synthetic project only. This does not establish
// Windows/WebView2 font metrics or physical pointer/IME behavior.
import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

await runStudio(async({page,open,commands})=>{
 const prose=page.locator('textarea.prose')
 const button=name=>page.getByRole('button',{name,exact:true})
 async function inspect(width,height,stage){
  await page.setViewportSize({width,height})
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
  const report=await page.evaluate(()=>{
   const buttons=[...document.querySelectorAll('.topbar button,.studio > footer button')].filter(b=>b.getClientRects().length)
   const name=b=>b.getAttribute('aria-label')||b.getAttribute('title')||b.textContent.trim()
   const rect=b=>{const r=b.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height,right:r.right,bottom:r.bottom}}
   const controls=buttons.map(b=>({name:name(b),...rect(b)}))
   const problems=[]
   for(let i=0;i<buttons.length;i++){
    const b=buttons[i],r=controls[i]
    if(r.x<-.5||r.right>innerWidth+.5||r.y<-.5||r.bottom>innerHeight+.5)problems.push(`${r.name}: outside viewport`)
    const hit=document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)
    if(!b.contains(hit))problems.push(`${r.name}: center belongs to another control`)
    for(const icon of b.querySelectorAll('svg')){
     const bounds=icon.getBoundingClientRect()
     if(bounds.left<r.x-.5||bounds.right>r.right+.5)problems.push(`${r.name}: icon exceeds its click area`)
    }
    const walker=document.createTreeWalker(b,NodeFilter.SHOW_TEXT)
    while(walker.nextNode()){
     const n=walker.currentNode,p=n.parentElement
     if(!n.textContent.trim()||!p.getClientRects().length||parseFloat(getComputedStyle(p).fontSize)===0)continue
     const range=document.createRange();range.selectNodeContents(n)
     const text=range.getBoundingClientRect()
     if(text.width>0&&(text.left<r.x-.5||text.right>r.right+.5))problems.push(`${r.name}: text exceeds its click area`)
    }
    for(let j=i+1;j<buttons.length;j++){
     const s=controls[j]
     if(Math.min(r.right,s.right)-Math.max(r.x,s.x)>.5&&Math.min(r.bottom,s.bottom)-Math.max(r.y,s.y)>.5)problems.push(`${r.name} overlaps ${s.name}`)
    }
   }
   return {controls,problems,topbarHeight:document.querySelector('.topbar').getBoundingClientRect().height}
  })
  console.log('TOOLBAR_GEOMETRY',JSON.stringify({width,height,stage,...report}))
  await page.screenshot({path:`/tmp/vss-toolbar-${width}-${stage}.png`})
  assert.deepEqual(report.problems,[],`${width}px ${stage}: visible text and button hit areas must fit`)
  assert.equal(report.topbarHeight,36,'the existing single-row header height is retained')
  if(width>1200)assert.ok(await page.getByTestId('open-story').evaluate(b=>parseFloat(getComputedStyle(b).fontSize)>0),'standard widths retain visible action captions')
  for(const name of ['总览','写作','故事骨架','导出作品','版本历史','创建命名版本','撤销章节操作','项目备份','立即保存'])assert.equal(await button(name).count(),1,`${name} retains its accessible name`)
  return report
 }
 const source='顶栏专项：𠮷😀。\n总览、写作与保存按钮保持独立。'
 await prose.fill(source);await button('立即保存').click();await page.locator('.save-state.clean').waitFor()
 assert.ok(commands.includes('save_document'),'the save button commits actual author text')
 await page.keyboard.press('F2')
 const rename=page.getByRole('dialog',{name:'重命名章节',exact:true})
 await rename.getByRole('textbox',{name:'章节名称'}).fill('顶栏专项章节𠮷')
 await rename.getByRole('button',{name:'保存名称',exact:true}).click();await rename.waitFor({state:'detached'})
 await page.getByTestId('structure-undo').waitFor()
 for(const [width,height] of [[750,510],[790,600],[900,650],[1024,768],[1200,800],[1201,800],[1280,800],[1320,840]]){
  await inspect(width,height,'writing')
  await button('总览').click();await page.getByRole('button',{name:'新建作品',exact:true}).waitFor()
  await inspect(width,height,'overview')
  await button('写作').click();await prose.waitFor({state:'visible'})
  await button('立即保存').click()
  assert.equal(await prose.inputValue(),source)
 }
 await page.setViewportSize({width:750,height:510})
 await button('导出作品').click()
 const exportDialog=page.getByRole('dialog',{name:'导出作品',exact:true});await exportDialog.waitFor()
 await exportDialog.getByRole('button',{name:'关闭',exact:true}).click()
 await exportDialog.waitFor({state:'detached'})
 await inspect(750,510,'after-export')
 assert.equal(await prose.inputValue(),source)
 await open();await page.getByTestId('structure-undo').waitFor()
 await inspect(750,510,'reopened')
 assert.equal(await prose.inputValue(),source,'viewport changes and actions preserve the saved SQLite body after reopen')
 console.log('Passed cold/warm toolbar geometry, exact accessible names, overview/writing and save at minimum/common widths')
},{startupTimeoutMs:900000,timeoutMs:30000})
