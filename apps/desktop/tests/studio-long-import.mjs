// P0-06-LONG-REGRESSION. Replace the picker with a synthetic UTF-8 stream.
// The decoder, import, project search and SQLite reopen use real services.
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {mkdtempSync,readdirSync,realpathSync,rmdirSync} from 'node:fs'
import {mkdir,writeFile} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {reader} from './fixture-disk.mjs'
import {verifyImportDisk} from './import-disk.mjs'
import {runStudio} from './studio-native.mjs'

const limit=8*1024*1024
const bytes=limit-128
const ending='旧船票上还有一行潮汐刻度'
const earlier=ending.slice(0,-1)+'印'
const name='潮痕'
const sha=text=>createHash('sha256').update(text).digest('hex')

// The text JSON fits by 100 bytes. Its search record also contains IDs,
// revisions and other metadata, pushing a single chapter past the same cap.
function fixture() {
  const first=[
    '　末班渡轮离岸时，林遥在候船室的失物箱里找到了父亲的伞。撑开来，伞布上还留着去年补过的两针蓝线。伞柄已经磨得发亮，摸上去有点暖，像刚刚有人握过。',
    '　“这把伞什么时候送来的？”她问。值班的姑娘把登记簿翻到昨天，沿着窄窄的一列字往下找。“清早六点。一个穿白雨衣的老人，说是有人要来取。”',
    '　那时海上刚起雾。父亲离开小岛已有九年，岛上认识他的人大多搬去了对岸。林遥捏着伞带上的铜扣，忽然想起小时候他教她看潮的办法。水退到第三根木桩，通往灯塔的路就会从海里露出来。'
  ].join('\n')
  const next=[
    '　灯塔的铁门掩着。林遥用伞尖抵住门缝，听见里面传来收音机的沙沙声。窗台上摆了一排小玻璃瓶，瓶口塞着写满日期的纸卷。最靠外的一只，写的是她离开小岛的那一天。',
    '　她把纸卷摊在膝头。纸上画着一道弯弯曲曲的海岸线，礁石和沙滩都涂成淡蓝色。小时候他们常在这里捡贝壳，每捡到一枚，父亲就让她在海图上点一颗星。',
    '　星星一直延伸到图纸边缘。最后一颗下面，父亲用铅笔画了一把小伞。伞尖所指的地方，正是老码头背风的那间船屋。她把纸卷放回瓶里，推开窗，看见一条小船正穿过薄雾。'
  ].join('\n')
  const last=[
    '　船屋里有一张旧桌子，桌面被盐水泡得起了毛。林遥拿伞柄敲了敲右边的抽屉，木头发出一声轻响，抽屉开了。',
    '　里面整整齐齐放着九封信。每一封都写着她的名字，邮票贴得端端正正，唯独收信的地址空着。她把信装进挎包，在桌前坐了一会儿。',
    '　门外，潮水又漫过了石阶。白雨衣的老人把缆绳套上木桩，隔着雨帘向她挥手。她也挥了挥手，把那把伞撑开，走进雨里。',
    '　上船前，她从口袋里取出夹在信封间的船票，翻到背面。天色渐暗，铅笔的印子很浅。她把票举到舱门边的灯下。'
  ].join('\n')
  const gap='\r\n'
  const marker='　门牌上刻着一个𠮷字。'
  if(process.env.VSS_LONG_IMPORT_STRESS==='1') {
    // Adjacent CJK punctuation and very long wrapped paragraphs exercise
    // both the editable textarea and the hidden selection measurement.
    const start='第一章'+gap+first
    const tail=last+'\r'+ending+'。\n'
    const passage=(last+first+next).replaceAll('\n','')
    const free=bytes-Buffer.byteLength(start+next+gap.repeat(3)+marker+tail)
    const section=passage.repeat(Math.floor(free/4/Buffer.byteLength(passage)))
    const left=free-Buffer.byteLength(section)*4
    const padding=passage.repeat(4).slice(0,Math.floor(left/3))+' '.repeat(left%3)
    return [start+section,marker+section+padding,next+section,section+tail].join(gap)
  }
  const road='　她把伞夹在臂弯里，沿着木栈桥往下走。旧时总在路口晒网的老人已经搬走了，墙上还挂着他用粉笔写下的潮汐表。远处传来一声汽笛。最后一块礁石露了出来，湿漉漉的石头上一串脚印直通塔下。'
  const boat='　小船在堤岸边停稳，白雨衣的老人朝她招了招手。他说父亲每年都来，最后一次来的时候，拎着一把坏了伞骨的黑伞。林遥跟在老人身后走回码头。船屋的锁已经锈了，钥匙转了两圈才打开。'
  const flat=text=>text.replaceAll('\n','')
  const start='第一章'+gap+first+road+flat(next)+boat+flat(last)
  const turn=next+boat+flat(last)
  const tail=flat(first)+road+flat(next)+boat+last+'\r'+ending+'。\n'
  // Keep the large synthetic filler away from the reviewed opening, the
  // continuation and the unique searchable ending.
  const passage='海上起了雾，灯还亮着。'
  function section(before,after) {
    const room=bytes/4-Buffer.byteLength(before+after)
    const pad=passage.repeat(Math.ceil(room/Buffer.byteLength(passage)))
    return before+pad.slice(0,Math.floor(room/3))+' '.repeat(room%3)+after
  }
  return section(start,gap)+section(marker,gap)+section(turn,gap)+section('',tail)
}

const text=fixture()
assert.equal(Buffer.byteLength(text),bytes)
assert.equal(Buffer.byteLength(JSON.stringify({text})),limit-100)
const digest=sha(text)
const out=process.env.VSS_LONG_IMPORT_EVIDENCE_DIR
if(out) await mkdir(out)
const root=realpathSync(mkdtempSync(join(tmpdir(),'vss-long-import-')))
let searchPage
const options={
  serviceTemp:root,timeoutMs:90000,manuscriptUtf8:text,
  afterReply(command,reply) {
    if(command==='project_search') searchPage=reply.value
    if(command==='choose_manuscript_source'&&!reply.error) {
      assert.equal(reply.value.fileName,name+'.txt')
      assert.equal(reply.value.encoding,'UTF-8')
      assert.equal(reply.value.bytes,bytes)
      assert.equal(sha(reply.value.text),digest)
    }
  },
}

// The synthetic earlier copy differs only in the penultimate character.
// Both versions stay in the test process. The webview receives just the same
// bounded preview and coordinates that it would get from a folder check.
async function locateLastEdit({page,request,delivery,req,last,chapterBytes}) {
  const existing=text.replace(ending,earlier)
  const saved=Buffer.from(text),old=Buffer.from(existing)
  assert.equal(old.length,saved.length)
  const byteOffset=bytes-6
  assert.ok(saved.subarray(0,byteOffset).equals(old.subarray(0,byteOffset)))
  assert.notEqual(saved[byteOffset],old[byteOffset])
  const line=saved.subarray(chapterBytes,byteOffset-1).toString().split(/\r\n?|\n/u).length
  const wanted={kind:'changed',chapterId:last.chapterId,page:last.page,byteOffset,
    pageStartByte:bytes-Buffer.byteLength(last.text),line,column:[...ending].length}
  const fileStem='潮痕旧稿'
  const selected={...req,options:{...req.options,fileStem}}
  const {error,value}=await request('test_verbatim_compare',{request:selected,token:null,existing})
  assert.equal(error,undefined)
  assert.deepEqual(value.files,[fileStem+'.txt'])
  assert.equal(value.existingDigest,sha(existing))
  assert.deepEqual(value.verbatim,{bytes,sha256:digest})
  assert.deepEqual(value.difference,wanted)
  assert.ok(!value.sample.includes(ending))
  const button=name=>delivery.getByRole('button',{name,exact:true})
  await button('返回设置').click()
  await delivery.getByLabel('文件名',{exact:true}).fill(fileStem)
  await button('核对文件 '+fileStem+'.txt').waitFor()
  await page.exposeFunction('compareLongDraft',req=>request('test_verbatim_compare',{request:req,token:null,existing}))
  await page.evaluate(()=>{
    let token
    window.checkedFolders=0
    const call=window.testCommand
    window.testCommand=async(cmd,args)=>{
      if(cmd==='choose_export_directory' && !token) {
        token=crypto.randomUUID()
        window.checkedFolders++
        return {value:{token,path:'D:\\试写\\上次交稿'}}
      }
      if(cmd==='release_export_directory' && args.token===token) {
        token=undefined
        return {}
      }
      if(cmd==='preview_export' && token && args.token===token) {
        window.comparedLongRequest=args.request
        return window.compareLongDraft(args.request)
      }
      return call(cmd,args)
    }
  })
  await button('选择文件夹').click()
  await button('定位首处差异').click()
  assert.deepEqual(await page.evaluate(()=>window.comparedLongRequest),selected)
  const mark=delivery.getByTestId('export-difference-mark')
  await mark.waitFor()
  assert.equal(await mark.textContent(),'度')
  const info=await delivery.getByTestId('export-difference-info').textContent()
  assert.ok(info.includes('第 '+(byteOffset+1)+' 字节') && info.includes('第 '+line+' 行第 '+wanted.column+' 列'))
  assert.ok(await mark.evaluate(el=>{
    const box=el.closest('pre').getBoundingClientRect(),glyph=el.getBoundingClientRect()
    return glyph.top>=box.top && glyph.bottom<=box.bottom && document.activeElement===el.closest('pre')
  }))
  assert.equal(await delivery.getByLabel('确认替换现有文件').isChecked(),false)
  assert.ok(await button('开始导出').isDisabled())
  const {chapterId,...location}=wanted
  return {...location,chapter:2,existingSha256:value.existingDigest}
}

try {
  await runStudio(async({page,request,open,commands,schema})=>{
    await page.setViewportSize({width:1280,height:800})
    const snap=async label=>{
      if(!out) return
      await page.mouse.move(4,4)
      await page.evaluate(()=>document.fonts.ready)
      await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
      const image=await page.screenshot({animations:'disabled'})
      await writeFile(join(out,label+'.png'),image,{flag:'wx'})
    }
    const inspect=reader(root)
    const [{id:projectId}]=(await request('list_projects',{})).value
    const role=(kind,label,scope=page)=>scope.getByRole(kind,{name:label,exact:true})
    const button=(label,scope)=>role('button',label,scope)
    const field=(label,scope)=>role('textbox',label,scope)
    const dialog=role('dialog','导入文稿')
    const confirm=role('dialog','确认导入')
    const rows=role('group','预览目录',dialog).getByRole('button')
    const split=button('拆分长章',dialog)
    const undo=button('撤销拆分',dialog)
    const create=button('导入为新作品',dialog)
    const commit=button('确认导入',confirm)
    const title=field('章节名称',dialog)
    const read=async()=>{
      const {error,value}=await request('refresh_project',{projectId})
      assert.equal(error,undefined)
      assert.equal(value.drafts.length,0)
      return value.works
    }
    await field('正文').fill('原有作品的最后一句。')
    await button('文件').click()
    await role('menuitem','导入文稿').click()
    await button('选择文件',dialog).waitFor()
    const [original]=await read()
    assert.equal(original.chapters[0].text,'原有作品的最后一句。')
    const originalDigest=sha(JSON.stringify(original))
    await page.evaluate(()=>{
      const call=window.testCommand
      window.importIds=[]
      window.testCommand=(cmd,args)=>{
        if (cmd==='import_manuscript') window.importIds.push(args.request.commandId)
        return call(cmd,args)
      }
    })
    await button('选择文件',dialog).click()
    await rows.first().waitFor()
    assert.equal(await rows.count(),1)
    assert.equal(await field('作品名称',dialog).inputValue(),name)
    assert.equal(await title.inputValue(),'第一章')
    assert.ok(await role('checkbox','在正文保留标题行',dialog).isChecked())
    await snap('01-warning')

    // An author can still choose the original single chapter, with a warning.
    await create.click()
    await commit.waitFor()
    assert.ok(await commit.isEnabled())
    const unsplit=await confirm.innerText()
    assert.match(unsplit,/1 章/)
    assert.match(unsplit,/项目搜索/)
    await snap('02-keep')
    await button('返回核对',confirm).click()
    const checkTail=async()=>{
      await button('末尾',dialog).click()
      assert.ok((await role('region','本章正文预览',dialog).textContent()).includes(ending))
    }
    const splitOnce=async()=>{
      await split.click()
      await rows.nth(1).waitFor()
      assert.equal(await rows.count(),2)
      assert.equal(await rows.first().getAttribute('title'),'第一章')
      assert.equal(await rows.nth(1).getAttribute('aria-pressed'),'true')
    }
    await splitOnce()
    await checkTail()
    await undo.click()
    await rows.nth(1).waitFor({state:'hidden'})
    assert.equal(await rows.count(),1)
    assert.equal(await title.inputValue(),'第一章')
    assert.ok(await split.isEnabled())
    await checkTail()
    await splitOnce()
    await snap('03-split')
    const second='第二章 明天的海图'
    await title.fill(second)
    assert.equal(await rows.nth(1).getAttribute('title'),second)
    await create.click()
    await commit.waitFor()
    const summary=await confirm.innerText()
    assert.match(summary,/2 章/)
    assert.doesNotMatch(summary,/项目搜索/)
    assert.equal(commands.filter(cmd=>cmd==='import_manuscript').length,0)
    assert.equal(sha(JSON.stringify(await read())),sha(JSON.stringify([original])))
    await snap('04-confirm')
    await commit.click()
    await dialog.waitFor({state:'detached'})
    const ids=await page.evaluate(()=>window.importIds)
    assert.equal(ids.length,1)

    async function verify() {
      const works=await read()
      assert.equal(works.length,2)
      assert.equal(sha(JSON.stringify(works.find(w=>w.id===original.id))),originalDigest)
      const work=works.find(w=>w.id!==original.id)
      assert.equal(work.title,name)
      assert.equal(work.revision,1)
      assert.equal(work.sectioned,true)
      assert.deepEqual(work.chapters.map(c=>[c.title,c.archived]),[['第一章',false],[second,false]])
      const [a,b]=work.chapters
      assert.ok(a.id!==b.id && a.text.length && b.text.length && b.text.includes(ending))
      const joined=a.text+b.text
      assert.equal(Buffer.byteLength(joined),bytes)
      assert.equal(sha(joined),digest)
      assert.ok(joined===text,'Split bodies must preserve all original UTF-8 text and line endings')
      const disk=verifyImportDisk(inspect,work,ids[0])
      await page.waitForFunction(id=>document.querySelector('textarea.prose')?.dataset.document===id,a.id)
      return {work:work.id,document:work.documentId,chapters:[a.id,b.id],
        sizes:[Buffer.byteLength(a.text),Buffer.byteLength(b.text)],opening:b.text.slice(0,64),disk}
    }
    const first=await verify()
    await page.evaluate(()=>window.synthetic.close())
    await page.waitForFunction(()=>window.synthetic.closed)
    await open()
    assert.deepEqual(await verify(),first)
    assert.equal(commands.filter(cmd=>cmd==='choose_manuscript_source').length,1)
    assert.equal(commands.filter(cmd=>cmd==='import_manuscript').length,1)

    // Search for the last sentence via the application and confirm the
    // selection lands on the continuation, including after CR normalization.
    await button('视图').click()
    await role('menuitem','项目搜索与引用').click()
    await field('查找文字').fill(ending)
    await page.getByLabel('类型',{exact:true}).selectOption('text')
    await button('搜索').click()
    const results=role('list','搜索结果')
    await results.waitFor({state:'attached'})
    assert.equal(searchPage.skipped,0)
    assert.equal(searchPage.limited,false)
    assert.equal(searchPage.hits.length,1)
    assert.equal(searchPage.hits[0].target.context.chapterId,first.chapters[1])
    await results.getByRole('button').click()
    await button('打开准确命中').waitFor()
    await snap('05-search')
    await button('打开准确命中').click()
    await page.waitForFunction(([id,phrase])=>{
      const el=document.querySelector('textarea.prose')
      return el?.dataset.document===id && document.activeElement===el &&
        el.value.slice(el.selectionStart,el.selectionEnd)===phrase
    },[first.chapters[1],ending])
    assert.ok(await field('正文').evaluate(el=>
      el.scrollTop>0 && Math.abs(el.scrollHeight-el.clientHeight-el.scrollTop)<=1
    ),'The selected final sentence must be on the last visible screen')
    await snap('06-located')

    // Wait out the ordinary preview before observing the request generated
    // by the checkbox. The source hash alone cannot distinguish TXT options.
    await page.getByTestId('open-export').click()
    const delivery=role('dialog','导出作品')
    const ready=delivery.locator('[data-testid=export-summary][data-source-hash]')
    const byteCount=delivery.getByTestId('verbatim-bytes')
    await ready.waitFor()
    assert.equal(await byteCount.count(),0)
    await page.evaluate(()=>{
      const call=window.testCommand
      window.testCommand=async(cmd,args)=>{
        const reply=await call(cmd,args)
        if(cmd==='preview_export' && args.review==null) {
          window.verbatimPreview={req:args.request,token:args.token,error:reply.error,
            hash:reply.value?.sourceHash,files:reply.value?.files,sample:reply.value?.sample,
            truncated:reply.value?.truncated,preview:reply.value?.verbatim}
        } else if(cmd==='preview_export' && args.review) {
          const page={req:args.request,token:args.token,value:reply.value}
          if(args.review.page===null) window.verbatimEnd=page
          else if(args.review.page===1) (window.verbatimStart??={})[args.review.chapterId]=page
        }
        return reply
      }
    })
    const verbatim=role('checkbox','原样拼接正文',delivery)
    assert.ok(!await verbatim.isChecked())
    await verbatim.check()
    await page.waitForFunction(()=>window.verbatimPreview)
    const {req,token,error,hash,files,sample,truncated,preview}=await page.evaluate(()=>window.verbatimPreview)
    assert.equal(error,undefined)
    assert.equal(token,null)
    assert.deepEqual(req,{projectId,workId:first.work,documentId:first.document,revision:first.disk.revision,
      chapterIds:first.chapters,options:{format:'txt',split:false,includeWork:false,includeChapter:false,
        separation:'verbatim',indent:false,lineEnding:'original',bom:false,fileStem:''}})
    await ready.waitFor()
    assert.equal(await ready.getAttribute('data-source-hash'),hash)
    assert.deepEqual(files,[name+'.txt'])
    assert.ok(await field('文件名',delivery).isEnabled())
    assert.ok(await button('自选章节',delivery).isEnabled())
    assert.ok(await button('开始导出',delivery).isDisabled())
    const display=value=>value.replace(/\r\n?/g,'\n')
    assert.equal(truncated,true)
    assert.ok(sample && sample.length<=8192 && [...sample].length===4096 && text.startsWith(sample),
      'TXT preview must show the first 4096 Unicode scalars of the original manuscript')
    assert.ok(display(await delivery.getByTestId('export-sample').textContent())===display(sample))
    // The preview and the separate in-memory render must each match the
    // complete UTF-8 input, including all text beyond the visible excerpt.
    assert.deepEqual(preview,{bytes,sha256:digest})
    assert.ok(preview.bytes>Buffer.byteLength(sample))
    assert.notEqual(preview.sha256,sha(sample))
    assert.ok(await byteCount.isVisible())
    assert.ok(await byteCount.evaluate((el,n)=>{
      const start=el.textContent.indexOf(n.toLocaleString()+' 字节')
      return start>=0 && !/[0-9,.]/u.test(el.textContent.charAt(start-1))
    },bytes),'The displayed byte count must cover the complete manuscript')
    const rendered=await request('test_verbatim_digest',{request:req})
    assert.equal(rendered.error,undefined)
    assert.deepEqual(rendered.value,{bytes,sha256:digest})
    await snap('07-export')

    await button('交稿核对',delivery).click()
    const continuation=role('listbox','按交稿顺序核对',delivery).getByRole('option').nth(1)
    assert.ok((await continuation.textContent()).includes(second))
    await continuation.click()
    await page.waitForFunction(id=>window.verbatimStart?.[id],first.chapters[1])
    const start=await page.evaluate(id=>window.verbatimStart[id],first.chapters[1])
    assert.deepEqual(start.req,req)
    assert.equal(start.token,null)
    assert.equal(start.value.chapterId,first.chapters[1])
    assert.equal(start.value.page,1)
    assert.ok(start.value.text.startsWith(first.opening),'A continuation cannot acquire a leading newline')
    await button('章末',delivery).click()
    const tail=delivery.getByTestId('export-review-text').filter({hasText:ending})
    await tail.waitFor()
    assert.equal(await continuation.getAttribute('aria-selected'),'true')
    const end=await page.evaluate(()=>window.verbatimEnd)
    assert.deepEqual(end.req,req)
    assert.equal(end.token,null)
    const last=end.value
    assert.equal(last.sourceHash,hash)
    assert.equal(last.chapterId,first.chapters[1])
    assert.equal(last.page,last.pages)
    assert.ok(last.text && text.endsWith(last.text),'The continuation must end with the original text')
    assert.ok(display(await tail.textContent())===display(last.text))
    assert.ok(await tail.evaluate((el,ending)=>{
      const node=el.firstChild
      const at=node.textContent.lastIndexOf(ending)
      if(at<2) return false
      const range=document.createRange()
      const y=offset=>{
        range.setStart(node,offset)
        range.setEnd(node,offset+1)
        return range.getBoundingClientRect().top
      }
      return y(at)>y(at-2)
    },ending),'A standalone CR before the last sentence must display as a line break')
    await snap('08-review')
    const difference=await locateLastEdit({page,request,delivery,req,last,chapterBytes:first.sizes[0]})
    await snap('09-difference')
    // The click only selects a character. Type through the real editor and
    // immediately recheck. A fresh preview must use the saved revision.
    const edit=button('回正文修改',delivery)
    assert.equal(await edit.count(),1)
    await edit.click()
    await delivery.waitFor({state:'detached'})
    const resume=button('继续核对 TXT')
    await resume.waitFor()
    await page.waitForFunction(id=>{
      const el=document.activeElement
      return el?.dataset.document===id && !el.readOnly &&
        el.value.slice(el.selectionStart,el.selectionEnd)==='度' &&
        el.selectionEnd===el.value.length-2 && el.scrollTop>0 &&
        Math.abs(el.scrollHeight-el.clientHeight-el.scrollTop)<=1
    },first.chapters[1])
    const beforeEdit=(await read()).find(w=>w.id===first.work)
    assert.equal(beforeEdit.revision,1)
    assert.equal(sha(beforeEdit.chapters.map(c=>c.text).join('')),digest)
    await snap('10-edit')
    await page.keyboard.insertText('印')
    await resume.click()
    await ready.waitFor()
    assert.equal(await verbatim.isChecked(),true)
    assert.equal(await field('文件名',delivery).inputValue(),'潮痕旧稿')
    assert.equal(await delivery.getByLabel('确认替换现有文件').count(),0)
    assert.ok(await button('开始导出',delivery).isDisabled())
    const revised={...req,revision:req.revision+1,options:{...req.options,fileStem:'潮痕旧稿'}}
    const fresh=await page.evaluate(()=>window.verbatimPreview)
    assert.deepEqual(fresh.req,revised)
    assert.equal(fresh.token,null)
    assert.notEqual(fresh.hash,hash)
    assert.deepEqual(fresh.preview,{bytes,sha256:difference.existingSha256})
    await button('选择文件夹',delivery).click()
    await delivery.locator('.export-comparison[data-state=match]').waitFor()
    assert.deepEqual(await page.evaluate(()=>window.comparedLongRequest),revised)
    assert.equal(await page.evaluate(()=>window.checkedFolders),2)
    assert.equal(await delivery.getByLabel('确认替换现有文件').isChecked(),false)
    assert.equal(await button('定位首处差异',delivery).count(),0)
    assert.ok(await button('开始导出',delivery).isDisabled())
    await snap('11-rechecked')
    await button('关闭',delivery).click()
    await delivery.waitFor({state:'hidden'})
    assert.equal(await resume.count(),0)
    await page.evaluate(()=>window.synthetic.close())
    await page.waitForFunction(()=>window.synthetic.closed)
    await open()
    const saved=await read()
    assert.equal(sha(JSON.stringify(saved.find(w=>w.id===original.id))),originalDigest)
    const updated=saved.find(w=>w.id===first.work)
    assert.equal(updated.revision,revised.revision)
    assert.deepEqual(updated.chapters.map(c=>c.id),first.chapters)
    assert.ok(updated.chapters.map(c=>c.text).join('')===text.replace(ending,earlier))
    const disk=verifyImportDisk(inspect,updated,ids[0])
    assert.equal(disk.bodySha256[0],first.disk.bodySha256[0])
    assert.notEqual(disk.bodySha256[1],first.disk.bodySha256[1])
    const editResult={from:'度',to:'印',revision:updated.revision,bodySha256:disk.bodySha256,
      rechecked:fresh.preview,folders:2,replaced:false}

    // P0-06-APPLY-CHANGE. Restore just the last changed glyph from a picked
    // snapshot, then verify the raw SQLite bodies after an independent open.
    const comparison=role('dialog','对照外部稿')
    const choose=button('选择对照稿',comparison)
    const compare=button('继续对照')
    const startAt=commands.length
    await button('文件').click()
    await role('menuitem','对照外部稿').click()
    await choose.click()
    await comparison.locator('[data-testid=file-comparison][data-state=different]').waitFor()
    assert.equal(await comparison.getByTestId('file-current-mark').textContent(),'印')
    assert.equal(await comparison.getByTestId('file-other-mark').textContent(),'度')
    assert.equal(await comparison.getByRole('button',{name:'下一处'}).isDisabled(),true)
    assert.ok(await comparison.evaluate(box=>box.innerText.length<1600))
    await snap('12-file-difference')
    await button('采纳此处',comparison).click()
    const confirmAdoption=role('dialog','确认采纳此处')
    await confirmAdoption.waitFor()
    assert.deepEqual(await confirmAdoption.locator('mark').allTextContents(),['印','度'])
    assert.ok(await confirmAdoption.evaluate(box=>box.innerText.length<1000))
    await snap('15-file-confirm')
    await button('确认采纳',confirmAdoption).click()
    await compare.waitFor()
    await button('撤销采纳').waitFor()
    await page.waitForFunction(id=>{
      const el=document.activeElement
      return el?.dataset.document===id && !el.readOnly &&
        el.value.slice(el.selectionStart,el.selectionEnd)==='度' &&
        el.selectionEnd===el.value.length-2 && el.scrollTop>0 &&
        Math.abs(el.scrollHeight-el.clientHeight-el.scrollTop)<=1
    },first.chapters[1])
    assert.equal(await resume.count(),0)
    await snap('13-file-selected')
    await compare.click()
    await choose.waitFor()
    assert.equal(await comparison.getByTestId('file-comparison').count(),0)
    assert.equal(commands.slice(startAt).filter(cmd=>cmd==='choose_manuscript_source').length,1)
    await choose.click()
    await comparison.locator('[data-testid=file-comparison][data-state=match]').waitFor()
    assert.match(await comparison.innerText(),/正文一致/u)
    assert.equal(await button('回正文修改',comparison).count(),0)
    await snap('14-file-match')
    await button('关闭',comparison).click()
    await comparison.waitFor({state:'hidden'})
    assert.equal(await compare.count(),0)
    const reviewCalls=commands.slice(startAt)
    assert.equal(reviewCalls.filter(cmd=>cmd==='choose_manuscript_source').length,2)
    assert.equal(reviewCalls.filter(cmd=>cmd==='save_document').length,1)
    assert.deepEqual(reviewCalls.filter(cmd=>cmd.includes('export')||cmd==='import_manuscript'),[])
    await page.evaluate(()=>window.synthetic.close())
    await page.waitForFunction(()=>window.synthetic.closed)
    await open()
    const restored=await read()
    assert.equal(sha(JSON.stringify(restored.find(w=>w.id===original.id))),originalDigest)
    const checked=restored.find(w=>w.id===first.work)
    assert.equal(checked.revision,updated.revision+1)
    assert.deepEqual(checked.chapters.map(c=>c.id),first.chapters)
    assert.ok(checked.chapters.map(c=>c.text).join('')===text)
    const recovered=verifyImportDisk(inspect,checked,ids[0])
    assert.deepEqual(recovered.bodySha256,first.disk.bodySha256)
    const externalResult={from:'印',to:'度',revision:checked.revision,bodySha256:recovered.bodySha256,
      adopted:true,picks:2,recheckedSha256:sha(checked.chapters.map(c=>c.text).join('')),exportCalls:0}
    const writes=commands.filter(cmd=>cmd==='write_export'||cmd==='choose_export_directory')
    assert.deepEqual(writes,[])
    assert.equal(commands.filter(cmd=>cmd==='import_manuscript').length,1)
    if(out) await writeFile(join(out,'trial.json'),JSON.stringify({
      schema,client:process.env.VSS_STUDIO_DIST==='1'?'dist':'source',picker:'synthetic',decoder:'Rust UTF-8',
      source:{name,bytes,sha256:digest,unsplitJsonBytes:Buffer.byteLength(JSON.stringify({text}))},
      chapters:['第一章',second].map((title,i)=>({title,bytes:first.sizes[i],sha256:first.disk.bodySha256[i]})),
      warning:true,undo:true,reopens:3,importReceipts:1,originalWorkUnchanged:true,editResult,externalResult,
      search:{text:ending,skipped:searchPage.skipped,hits:searchPage.hits.length,selectedChapter:2},
      difference,
      verbatim:{...rendered.value,preview,truncated,file:files[0],sections:req.chapterIds.length,reviewedChapter:2,
        options:req.options,exportWrites:writes.length},
    },null,2)+'\n',{flag:'wx'})
    console.log('PASS long import, split, reopen, search and byte-identical in-memory TXT rendering',{
      bytes,sha256:digest,chapterBytes:first.sizes,skipped:searchPage.skipped,hits:searchPage.hits.length,
      preview,truncated,rendered:rendered.value,difference,editResult,externalResult,exportWrites:writes.length,
    })
  },options)
} finally {
  if(!readdirSync(root).length) rmdirSync(root)
}
