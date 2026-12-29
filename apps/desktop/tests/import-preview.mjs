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
      postMessage() { window.release = () => this.onmessage({data:{headings:[]}}) },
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
  assert.deepEqual(errors,[])
} finally {await browser.close()}
