// Browser test of the actual production worker and React component, backed by
// in-memory Vite assets and synthetic text only. No project or native bridge.
import assert from 'node:assert/strict'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { chromium } from 'playwright'
import { build } from 'vite'
import { chromiumExecutable } from './studio-native.mjs'

const out = process.env.VSS_IMPORT_PREVIEW_EVIDENCE_DIR
if (out) await mkdir(out)
const fixture = String.raw`
  import React from 'react'
  import {createRoot} from 'react-dom/client'
  import {ChapterPreview} from '/src/manuscriptImport/ChapterPreview'
  import '/src/studio.css'
  const root = createRoot(document.getElementById('root'))
  const save = chapters => {window.chapters = chapters}
  const Native = window.Worker
  window.Worker = function(...args) {
    if (window.fail) throw Error('Synthetic worker failure')
    if (window.hold) return {
      postMessage() { window.release = (data={headings:[]}) => this.onmessage({data}) },
      terminate() { window.retired = true },
    }
    return new Native(...args)
  }
  let serial = 0
  window.preview = (text,format='txt') => {
    window.chapters = undefined
    const key = ++serial
    window.lock = disabled => root.render(<React.StrictMode><ChapterPreview
      key={key} text={text} format={format} disabled={disabled} onChange={save}/>
    </React.StrictMode>)
    window.lock(false)
  }
`
const bundle = await build({
  configFile:false,logLevel:'error',
  plugins:[{
    name:'preview-synthetic',
    resolveId(id) {if (id === 'preview-test') return '\0preview-test.jsx'},
    load(id) {if (id === '\0preview-test.jsx') return fixture},
  }],
  build:{write:false,rolldownOptions:{input:'preview-test'}},
})
const assets = new Map(bundle.output.map(item => ['/'+item.fileName,item]))
const entry = bundle.output.find(item => item.type === 'chunk' && item.isEntry)
const css = bundle.output.filter(item => item.fileName.endsWith('.css')).map(item => item.source).join('\n')
const browser = await chromium.launch({headless:true,executablePath:chromiumExecutable()})
try {
  const page = await browser.newPage({viewport:{width:880,height:420}})
  page.setDefaultTimeout(12000)
  const errors = []
  page.on('pageerror',e => errors.push(e.message))
  await page.context().route('**/*', route => {
    const url = new URL(route.request().url())
    if (url.origin !== 'http://127.0.0.1') return route.abort()
    if (url.pathname === '/') return route.fulfill({
      contentType:'text/html; charset=utf-8',
      body:'<!doctype html><html lang="zh-CN"><meta charset="utf-8"><style>'+css+'</style>'+
        '<div class="studio" id="root" style="background:var(--panel)"></div>'+
        '<script type="module" src="/'+entry.fileName+'"></script></html>',
    })
    const file = assets.get(url.pathname)
    if (!file) return route.abort()
    return route.fulfill({contentType:'text/javascript; charset=utf-8',body:file.code ?? file.source})
  })
  await page.goto('http://127.0.0.1/')
  const show = (text,format='txt') => page.evaluate(([t,f]) => window.preview(t,f),[text,format])
  const button = name => page.getByRole('button',{name,exact:true})
  const label = name => page.getByLabel(name,{exact:true})
  const count = n => page.waitForFunction(n => window.chapters?.length === n,n)
  const chapters = () => page.evaluate(() => window.chapters)
  const stable = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
  const snap = async name => {
    if (!out) return
    await page.mouse.move(0,0)
    await stable()
    await page.screenshot({path:join(out,name+'.png')})
  }
  const mode = label('分章方式')
  const keep = label('在正文保留标题行')
  const name = label('章节名称')
  const jump = label('跳转章节')
  const active = page.locator('.cp-list [aria-pressed=true]')
  const body = label('本章正文预览')
  const raw = '　题记  \r\n\r第一章　归港\r\n第一章　归港\n　海水𠮷。\r尾声'
  await show(raw)
  await count(4)
  assert.equal(await mode.inputValue(),'chinese')
  assert.equal(await keep.isChecked(),true)
  assert.equal((await chapters()).map(c => c.text).join(''),raw)
  await active.press('ArrowDown')
  await active.press('ArrowDown')
  assert.equal(await name.inputValue(),'第一章　归港')
  await snap('01-txt')
  await name.fill('　潮声　')
  await keep.uncheck()
  const extracted = [
    {title:'序言',text:'　题记  \r\n\r'}, {title:'第一章　归港',text:''},
    {title:'潮声',text:'　海水𠮷。\r'}, {title:'尾声',text:''},
  ]
  assert.deepEqual(await chapters(),extracted)
  await button('并回正文').click()
  await count(3)
  assert.equal((await chapters())[1].text,'第一章　归港\n　海水𠮷。\r')
  await button('撤销并回').click()
  await count(4)
  assert.equal(await name.inputValue(),'　潮声　')
  assert.deepEqual(await chapters(),extracted)
  await name.fill('')
  assert.equal(await chapters(),null)
  await active.press('Home')
  await button('检查名称').click()
  assert.ok(await name.evaluate(el => el === document.activeElement))
  await name.fill('𠮷'.repeat(101))
  assert.equal(await chapters(),null)
  await name.fill('潮\ufffe声')
  assert.equal(await chapters(),null)
  await name.fill('𠮷'.repeat(100))
  await count(4)
  await name.fill('潮')
  await name.press('Control+End')
  const session = await page.context().newCDPSession(page)
  await session.send('Input.imeSetComposition',{text:'声',selectionStart:1,selectionEnd:1})
  await stable()
  assert.equal(await chapters(),null)
  await page.keyboard.press('Enter')
  assert.ok(await name.evaluate(el => el === document.activeElement))
  await session.send('Input.insertText',{text:'声'})
  await session.detach()
  await count(4)
  assert.deepEqual(await chapters(),extracted)
  await page.evaluate(() => window.lock(true))
  await page.locator('.chapter-preview[inert]').waitFor()
  assert.deepEqual(await chapters(),extracted)
  console.log('PASS raw mixed endings, duplicate and empty chapters, merge, restore, rename, IME and disabled state')

  async function fits() {
    await stable()
    const layout = await page.evaluate(() => {
      const root = document.querySelector('.chapter-preview')
      const pane = root.querySelector('.cp-body')
      const outside = []
      for (const el of root.querySelectorAll('button,select,input')) {
        if (el.closest('.cp-list') || el.disabled) continue
        const r = el.getBoundingClientRect()
        const target = document.elementFromPoint(r.left+r.width/2,r.top+r.height/2)
        if (r.left < 0 || r.right > innerWidth + .5 || r.top < 0 || r.bottom > innerHeight + .5 ||
            !el.contains(target)) outside.push(el.getAttribute('aria-label') || el.textContent)
      }
      return {outside,height:pane.clientHeight,overflow:root.scrollWidth-root.clientWidth}
    })
    assert.deepEqual(layout.outside,[])
    assert.ok(layout.height >= 50 && layout.overflow < 2,JSON.stringify(layout))
  }
  await page.setViewportSize({width:645,height:245})
  await page.evaluate(() => document.querySelector('.studio').dataset.theme = 'light')
  const md = '# 海风\r\n简介\n## 海面 ##\r~~~md\r## 围栏内的标题\r~~~~\r### 甲板\r\n## 海面\n\r尾声'
  await show(md,'md')
  await count(4)
  assert.equal(await mode.inputValue(),'markdown')
  assert.equal((await chapters()).map(ch => ch.text).join(''),md)
  await label('标题级别').selectOption('2')
  await count(3)
  await active.press('End')
  await fits()
  await snap('02-markdown')
  await keep.uncheck()
  assert.deepEqual(await chapters(),[
    {title:'序言',text:'# 海风\r\n简介\n'},
    {title:'海面',text:'~~~md\r## 围栏内的标题\r~~~~\r### 甲板\r\n'},
    {title:'海面',text:'\r尾声'},
  ])
  await button('并回正文').click()
  await count(2)
  await fits()
  await snap('03-merge')
  assert.equal(await body.textContent(),'~~~md\n## 围栏内的标题\n~~~~\n### 甲板\n## 海面\n\n尾声')
  assert.ok((await chapters())[1].text.endsWith('## 海面\n\r尾声'))
  await button('撤销并回').click()
  await name.fill('非法章名'.repeat(50))
  await fits()
  assert.equal(await chapters(),null)
  await name.fill('新航线')
  await count(3)
  await mode.selectOption('single')
  await count(1)
  assert.deepEqual(await chapters(),[{title:'第一章',text:md}])
  await mode.selectOption('markdown')
  await count(3)
  assert.equal((await chapters())[2].title,'新航线')
  console.log('PASS fenced Markdown, heading levels, correction after switching modes, narrow light layout')

  await page.evaluate(() => { window.fail = true })
  await show('第一章\n北岸\n第二章\n南岸')
  await button('重新识别').waitFor()
  assert.equal(await chapters(),null)
  await page.evaluate(() => { window.fail = false })
  await button('重新识别').click()
  await count(2)
  await page.evaluate(() => { window.hold = true })
  await mode.selectOption('markdown')
  await page.waitForFunction(() => !!window.release)
  assert.equal(await chapters(),null)
  await page.evaluate(() => { window.hold = false })
  await mode.selectOption('chinese')
  await count(2)
  await page.evaluate(() => window.release())
  await stable()
  assert.ok(await page.evaluate(() => window.retired))
  assert.equal((await chapters()).length,2)
  await show('第一章\n第二章\n')
  await count(2)
  await keep.uncheck()
  await page.getByText(/移除标题行后整篇为空/).waitFor()
  assert.equal(await chapters(),null)
  await keep.check()
  await count(2)
  await show('甲\u000b乙')
  await page.getByText(/控制字符/).waitFor()
  assert.equal(await chapters(),null)
  console.log('PASS unavailable worker, retry, late reply isolation and empty-result guard')

  await page.evaluate(() => {
    const heading = '第一章　归港\n'
    const line = heading + 'a'.repeat(4110) + '🐳\r\n'
    window.source = line.repeat(2000)
    document.querySelector('.studio').dataset.theme = 'dark'
    window.preview(window.source)
  })
  await count(2000)
  const rows = page.locator('.cp-list button')
  assert.equal(await rows.count(),30)
  assert.equal(await page.evaluate(() => window.chapters.map(c => c.text).join('') === window.source),true)
  await jump.fill('２０００')
  await jump.press('Enter')
  assert.match(await active.getAttribute('aria-label'),/第 2000 章/)
  assert.ok(await active.evaluate(el => el === document.activeElement))
  await fits()
  await snap('04-long')
  await button('末尾').click()
  assert.ok((await body.textContent()).endsWith('🐳\n'))
  assert.ok(await body.evaluate(el => el.scrollTop > 0 && el.scrollTop+el.clientHeight >= el.scrollHeight-1))
  await button('开头').click()
  await button('下一页').click()
  await button('上一页').click()
  assert.ok((await body.textContent()).startsWith('第一章　归港'))
  await active.press('PageUp')
  assert.match(await active.getAttribute('aria-label'),/第 1970 章/)
  await active.press('Home')
  await button('下一页目录').click()
  assert.match(await active.getAttribute('aria-label'),/第 31 章/)
  await jump.fill('2001')
  await jump.press('Enter')
  await page.getByText(/请输入 1 至 2000/).waitFor()
  assert.match(await active.getAttribute('aria-label'),/第 31 章/)
  await page.evaluate(() => window.preview(window.source+'第一章\n末尾'))
  await page.getByText(/最多 2,000 章/).waitFor()
  assert.equal(await chapters(),null)
  await page.getByText('首章并回后转为序言').waitFor()
  await button('并回正文').click()
  assert.equal(await name.inputValue(),'序言')
  assert.equal(await chapters(),null)
  await active.press('ArrowDown')
  await button('并回正文').click()
  await count(2000)
  assert.equal(await page.evaluate(() => window.chapters.map(c => c.text).join('') === window.source+'第一章\n末尾'),true)
  assert.equal(await page.evaluate(() => JSON.stringify({...localStorage,...sessionStorage}).includes('归港')),false)
  console.log('PASS 2000 chapters, bounded DOM, end pages, keyboard jump and recoverable overflow')

  // The stored body fits by itself. It exceeds the native budget only
  // after adding the chapter title and other search projection metadata.
  await page.evaluate(() => {
    const half = '岸'.repeat(1398040)
    window.prose = '原稿序言\r' + half + '月落。\r\n　新的一天。' + half + '𠮷字。\r'
    window.source = '原稿序言\r# 长夜\n' + window.prose.slice('原稿序言\r'.length)
    window.preview(window.source,'md')
  })
  await count(2)
  const split = button('拆分长章')
  await split.waitFor()
  await active.press('End')
  await name.fill('北岸')
  await keep.uncheck()
  await fits()
  await snap('05-warning')
  await page.evaluate(() => { window.hold=true; window.retired=false; window.release=null })
  await split.click()
  await page.waitForFunction(() => !!window.release)
  assert.equal(await chapters(),null)
  assert.ok(await keep.isDisabled())
  assert.ok(await page.locator('input[aria-label="跳转章节"]').isDisabled())
  await button('取消拆分').click()
  await count(2)
  await page.evaluate(() => { window.hold=false; window.fail=true; window.release() })
  await stable()
  assert.ok(await page.evaluate(() => window.retired && window.chapters.length === 2))
  await split.click()
  await page.getByText(/暂时无法拆分/).waitFor()
  await count(2)
  assert.ok(await page.evaluate(() => window.chapters.map(c => c.text).join('') === window.prose))
  await page.evaluate(() => { window.fail=false })
  await split.click()
  await count(3)
  await fits()
  await snap('06-split')
  assert.ok(await active.evaluate(el => el === document.activeElement))
  assert.ok(await mode.isDisabled())
  assert.equal(await name.inputValue(),'北岸（续）')
  const previewSummary = () => page.evaluate(() => ({
    titles:window.chapters.map(c => c.title),same:window.chapters.map(c => c.text).join('') === window.prose,
    middle:window.chapters[1].text.slice(-5),next:window.chapters[2]?.text.slice(0,6),
  }))
  assert.deepEqual(await previewSummary(),{
    titles:['序言','北岸','北岸（续）'],same:true,middle:'月落。\r\n',next:'　新的一天。',
  })
  await name.fill('日出')
  assert.deepEqual((await previewSummary()).titles,['序言','北岸','日出'])
  await button('撤销拆分').click()
  await count(2)
  assert.ok(await mode.isEnabled())
  assert.equal(await name.inputValue(),'北岸')
  assert.ok(await active.evaluate(el => el === document.activeElement))
  assert.ok((await previewSummary()).same)
  await split.click()
  await count(3)
  assert.deepEqual((await previewSummary()).titles,['序言','北岸','北岸（续）'])
  console.log('PASS mixed-ending long chapter, omitted heading, worker cancellation, retry, rename and undo')

  await page.evaluate(() => {
    window.source = '第一章\n' + '\t'.repeat(4194304) + '尾\n' + '第二章\n云\n'.repeat(1999)
    window.preview(window.source)
  })
  await count(2000)
  await page.getByText(/拆分后将超过 2,000 章/).waitFor()
  assert.equal(await split.count(),0)
  assert.ok(await page.evaluate(() => window.chapters.map(c => c.text).join('') === window.source))
  await active.press('ArrowDown')
  await button('并回正文').click()
  await count(1999)
  await split.click()
  await count(2000)
  assert.ok(await page.evaluate(() => window.chapters.map(c => c.text).join('') === window.source))
  assert.equal(await rows.count(),30)
  await button('撤销拆分').click()
  await button('撤销并回').click()
  await count(2000)
  assert.ok(await page.evaluate(() => window.chapters.map(c => c.text).join('') === window.source))
  console.log('PASS 2,000 chapter limit with dense escapes, join, split, undo both, exact source preserved')

  // A long split can finish while the author is editing the work title,
  // or while the entire preview is hidden behind the source picker.
  await page.evaluate(() => {
    const other=document.createElement('input')
    other.id='external-title'
    other.style.position='absolute'
    document.body.append(other)
    window.source='第一章\n海岸\n'.repeat(22)+'第二章\n'+'\t'.repeat(4194304)
    window.preview(window.source)
  })
  await count(23)
  for (const hide of [false,true]) {
    await page.evaluate(() => {window.hold=true; window.release=null})
    await split.click()
    await page.waitForFunction(() => !!window.release)
    await page.evaluate(hide => {
      if (hide) {
        document.querySelector('.studio').style.display='none'
        window.lock(true)
      }
      document.getElementById('external-title').focus()
    },hide)
    await stable()
    await page.evaluate(() => window.release([[2097156]]))
    await count(24)
    if (hide) await page.evaluate(() => {
      document.querySelector('.studio').style.display=''
      window.lock(false)
    })
    await stable()
    assert.equal(await page.evaluate(() => document.activeElement.id),'external-title')
    assert.equal(await active.locator('small').textContent(),'空章')
    assert.match(await page.locator('.cp-counts').textContent(),/仅标题 1　空章 1/)
    assert.ok(await active.evaluate(el => {
      const r=el.getBoundingClientRect(), list=el.parentElement.getBoundingClientRect()
      return r.top >= list.top-1 && r.bottom <= list.bottom+1
    }))
    assert.ok(await page.evaluate(() => window.chapters.map(c => c.text).join('') === window.source))
    await button('撤销拆分').click()
    await count(23)
    await active.press('Home')
  }
  console.log('PASS delayed split preserves external focus, shows the continuation on reentry, counts blank and title-only chapters')
  assert.deepEqual(errors,[])
} finally {await browser.close()}
