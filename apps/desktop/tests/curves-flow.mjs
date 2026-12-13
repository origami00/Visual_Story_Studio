// Synthetic browser + actual frontend invoke adapter. Native persistence,
// provenance, scope and rollback are independently covered by real SQLite tests.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { build } from 'vite'
import { chromium } from 'playwright'

const projectId=randomUUID(),documentId=randomUUID(),workId=randomUUID(),templateId=randomUUID(),definitionId=randomUUID(),levelA=randomUUID(),levelB=randomUUID(),levelC=randomUUID()
const node=(title,parentId,order,index)=>({id:randomUUID(),title,parentId,order,templateId,levelId:index===1?levelA:index===2?levelB:levelC,
  levelName:index===1?'故事':index===2?'幕':'场',levelIndex:index,nodeType:index===3?'terminal':'container',allowChildren:index!==3,archived:false,revision:1})
const root=node('渡口',null,0,1),a=node('第一幕',root.id,0,2),b=node('第二幕',root.id,1,2),a1=node('到达',a.id,0,3),a2=node('发现',a.id,1,3),b1=node('追踪',b.id,0,3),b2=node('离开',b.id,1,3)
const series=(name,parentNodeId)=>({id:randomUUID(),name,parentNodeId,definitionId,revision:1})
const main=series('作者设计',root.id),peer=series('备选走势',root.id),lowerA=series('第一幕采样',a.id),lowerB=series('第二幕采样',b.id)
const point=(s,n,value,weight=1,locked=false)=>({id:randomUUID(),seriesId:s.id,nodeId:n.id,value,weight,locked,annotation:'保留批注\r\n𠮷',isTurningPoint:false,sourceType:'manual',revision:1,derivedValue:null,provenance:null})
const initial={projectId,documentId,workId,workTitle:'合成渡口',templateId,revision:7,structureRevision:1,nodes:[root,a,b,a1,a2,b1,b2],
  definitions:[{id:definitionId,revision:1,isSystem:false,templateId,name:'戏剧张力',metricType:'dramatic_tension',description:'合成量表',scaleMin:0,scaleMax:10,aggregationMethod:'weighted_mean',direction:'higher',applicableLevelTypes:['container','terminal']}],
  series:[main,peer,lowerA,lowerB],points:[point(main,a,9,1,true),point(main,b,7),point(peer,a,8),point(peer,b,6),point(lowerA,a1,2),point(lowerA,a2,8,3),point(lowerB,b1,4),point(lowerB,b2,10)],analysis:[],history:[]}
const {output}=await build({configFile:false,envDir:false,publicDir:false,logLevel:'warn',build:{write:false,minify:false,cssCodeSplit:false,
  rolldownOptions:{input:'tests/curves-fixture.tsx',output:{format:'iife'}}}})
let browser
try{
  browser=await chromium.launch({headless:true,executablePath:process.env.VSS_CURVE_BROWSER})
  const page=await browser.newPage({viewport:{width:1200,height:820}}),errors=[]
  page.on('pageerror',error=>errors.push(error.message))
  await page.route('**/*',route=>route.fulfill({contentType:'text/html',body:'<!doctype html><meta charset="utf-8"><div id="root"></div>'}))
  await page.goto('https://synthetic-curves.test')
  await page.evaluate(initial=>{
    const copy=value=>structuredClone(value)
    const host=window.__curveHost={projectId:initial.projectId,documentId:initial.documentId,workId:initial.workId,dirty:false,closed:false,blocked:0,requestClose:()=>{}}
    const state=window.__curveTest={data:initial,calls:[],fail:false,snapshots:new Map()}
    const analyze=()=>{
      state.data.analysis=state.data.series.map(series=>{
        const samples=state.data.nodes.filter(n=>n.parentId===series.parentNodeId&&!n.archived).sort((a,b)=>a.order-b.order).map(node=>{
          const point=state.data.points.find(p=>p.seriesId===series.id&&p.nodeId===node.id)??null
          return {nodeId:node.id,title:node.title,order:node.order,point, trusted:!!point,candidateTrusted:point?.derivedValue!=null,reason:point?null:'尚未评分'}
        })
        const values=samples.filter(s=>s.trusted).map(s=>s.point.value)
        return {seriesId:series.id,samples,total:samples.length,scored:values.length,missing:samples.length-values.length,stale:0,minimum:values.length?Math.min(...values):null,maximum:values.length?Math.max(...values):null,
          mean:values.length?values.reduce((a,b)=>a+b,0)/values.length:null,first:values[0]??null,last:values.at(-1)??null,delta:values.length?values.at(-1)-values[0]:null}
      })
    }
    analyze()
    window.__TAURI_INTERNALS__={invoke:async(command,args)=>{
      state.calls.push({command,args:copy(args)})
      if(command==='read_curves')return copy(state.data)
      if(command==='preview_curve_history')return copy(state.snapshots.get(args.id))
      if(command!=='mutate_curves')throw new Error('未配置的合成接口')
      const request=args.request,action=request.action
      if(state.fail){state.fail=false;throw new Error('合成磁盘拒绝')}
      if(request.projectId!==host.projectId||request.documentId!==host.documentId||request.workId!==host.workId||request.expectedRevision!==state.data.revision||request.expectedStructureRevision!==state.data.structureRevision)throw new Error('REVISION_CONFLICT')
      if(action.kind==='setPoints'){
        for(const input of action.points){let point=state.data.points.find(p=>p.seriesId===action.seriesId&&p.nodeId===input.nodeId)
          if(point)Object.assign(point,input,{sourceType:'manual',revision:point.revision+1})
          else state.data.points.push({id:crypto.randomUUID(),seriesId:action.seriesId,...input,sourceType:'manual',revision:1,derivedValue:null,provenance:null})}
      }else if(action.kind==='aggregate'){
        const target=state.data.series.find(s=>s.id===action.seriesId)
        for(const id of action.sourceSeriesIds){const source=state.data.series.find(s=>s.id===id),inputs=state.data.points.filter(p=>p.seriesId===id),candidate=inputs.reduce((sum,p)=>sum+p.value*p.weight,0)/inputs.reduce((sum,p)=>sum+p.weight,0)
          const p=state.data.points.find(p=>p.seriesId===target.id&&p.nodeId===source.parentNodeId);p.derivedValue=candidate;if(p.sourceType==='derived'&&!p.locked)p.value=candidate}
      }else if(action.kind==='editDefinition'){Object.assign(state.data.definitions.find(d=>d.id===action.id),action.data);state.data.definitions.find(d=>d.id===action.id).revision++}
      else throw new Error('未配置的合成操作')
      state.data.revision++;analyze()
      const entry={id:crypto.randomUUID(),name:'合成保存',revision:state.data.revision,createdAt:Date.now()}
      state.snapshots.set(entry.id,{...copy(state.data),history:[]});state.data.history.unshift(entry)
      return copy(state.data)
    }}
  },initial)
  for(const css of output.filter(file=>file.fileName.endsWith('.css')))await page.addStyleTag({content:css.source})
  await page.addScriptTag({content:output.find(file=>file.type==='chunk'&&file.isEntry).code})
  page.setDefaultTimeout(12000)
  const button=name=>page.getByRole('button',{name,exact:true}),field=name=>page.getByLabel(name,{exact:true})
  const state=()=>page.evaluate(()=>({data:window.__curveTest.data,calls:window.__curveTest.calls,host:window.__curveHost}))
  const dialog=page.getByRole('dialog',{name:'故事曲线',exact:true})
  await dialog.waitFor();await field('评分：第一幕').waitFor()
  await field('对比走势').selectOption(peer.id)
  assert.equal(await page.getByRole('img',{name:/作者设计与备选走势/}).count(),1)
  await field('评分：第一幕').fill('8.5')
  await field('曲线批注：第一幕').fill('新批注\n\n𠮷字')
  assert.equal((await state()).host.dirty,true)
  await page.evaluate(()=>window.__curveHost.requestClose());assert.equal((await state()).host.closed,false)
  assert.equal(await field('父级故事节点').isDisabled(),true)
  await button('关闭').click();await button('继续编辑').click()
  assert.equal(await field('评分：第一幕').inputValue(),'8.5')
  assert.equal((await state()).calls.filter(c=>c.command==='mutate_curves').length,0)
  await field('评分：第一幕').dispatchEvent('compositionstart',{data:'合成组词'})
  await field('评分：第一幕').press('Control+s')
  assert.equal((await state()).calls.filter(c=>c.command==='mutate_curves').length,0)
  await field('评分：第一幕').dispatchEvent('compositionend',{data:'合成组词'})
  await page.evaluate(()=>{window.__curveTest.fail=true})
  await button('保存评分').click();await page.getByRole('alert').filter({hasText:'合成磁盘拒绝'}).waitFor()
  assert.equal(await field('评分：第一幕').inputValue(),'8.5')
  const failed=(await state()).calls.filter(c=>c.command==='mutate_curves').at(-1)
  await button('保存评分').click();await page.waitForFunction(()=>!window.__curveHost.dirty)
  let observed=await state(),last=observed.calls.filter(c=>c.command==='mutate_curves').at(-1)
  assert.equal(last.args.request.commandId,failed.args.request.commandId)
  assert.equal(last.args.request.action.points[0].locked,true)
  assert.equal(last.args.request.action.points[0].annotation,'新批注\r\n\r\n𠮷字')
  console.log('PASS curve comparison, score/annotation preservation, IME/host-close guards and idempotent retry')

  await button('编辑指标').click()
  const form=page.getByRole('dialog',{name:'编辑曲线指标',exact:true})
  await form.getByLabel('指标说明',{exact:true}).fill('保留真实量表')
  await button('保存指标').click();await form.waitFor({state:'hidden'})
  last=(await state()).calls.filter(c=>c.command==='mutate_curves').at(-1)
  assert.equal(last.args.request.action.kind,'editDefinition')
  assert.equal(Object.hasOwn(last.args.request.action.data,'id'),false)
  await page.getByText('从下级曲线更新自动候选',{exact:true}).click()
  await button('更新自动候选').click();await page.waitForFunction(()=>!window.__curveHost.dirty)
  observed=await state();last=observed.calls.filter(c=>c.command==='mutate_curves').at(-1)
  assert.deepEqual(last.args.request.action.sourceSeriesIds,[lowerA.id,lowerB.id])
  const p=observed.data.points.find(p=>p.seriesId===main.id&&p.nodeId===a.id)
  assert.equal(p.value,8.5);assert.equal(p.locked,true);assert.equal(p.derivedValue,6.5)
  await button('曲线历史').click();await page.getByRole('dialog',{name:'曲线历史 · 只读快照'}).waitFor()
  assert.equal(await page.getByRole('dialog',{name:'曲线历史 · 只读快照'}).getByRole('button',{name:'保存评分'}).count(),0)
  await button('关闭曲线历史').click()
  await page.setViewportSize({width:760,height:550})
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false)
  await button('关闭').click();await dialog.waitFor({state:'hidden'})
  await button('重开曲线').click();await field('评分：第一幕').waitFor()
  assert.equal(await field('评分：第一幕').inputValue(),'8.5')
  await page.evaluate(()=>window.__curveHost.requestClose());await dialog.waitFor({state:'hidden'})
  assert.equal((await state()).host.closed,true);assert.deepEqual(errors,[])
  console.log('PASS indicator edit allowlist, source-only aggregate request, locked effective value, readonly history, narrow layout and reopen')
}finally{await browser?.close()}
