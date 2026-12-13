// Real React / synthetic IPC on Linux Chromium; not a Windows native claim.
import assert from 'node:assert/strict'
import { chromium } from 'playwright'
import { createServer } from 'vite'
const server=await createServer({root:process.cwd(),server:{host:'127.0.0.1',port:0}})
await server.listen()
const browser=await chromium.launch({executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH || '/usr/bin/chromium',headless:true})
const page=await browser.newPage({viewport:{width:1080,height:760}})
const errors=[];page.on('pageerror',error=>errors.push(error.message))
try{
 const address=server.httpServer.address();await page.goto(`http://127.0.0.1:${address.port}/tests/variants-fixture.html`)
 const body=page.getByLabel('变体正文',{exact:true});await body.waitFor()
 await body.fill('原稿\n尾\n先提交');await page.getByRole('button',{name:'保存正文',exact:true}).click()
 await page.getByRole('alert').waitFor();await body.fill('原稿\n尾\n后来改稿');await page.getByRole('button',{name:'保存正文',exact:true}).click()
 await page.waitForFunction(()=>window.variantFixture.state().attempts.length===2)
 await page.getByText('已保存',{exact:true}).waitFor()
 let state=await page.evaluate(()=>window.variantFixture.state());assert.equal(state.checks.length,1);assert.equal(state.attempts[0].text,'原稿\r\n尾\r\n先提交');assert.equal(state.attempts[1].expectedRevision,2)
 await page.getByRole('button',{name:'合成引用稿 · 引用',exact:true}).click();await page.waitForFunction(()=>document.querySelector('textarea')?.readOnly===true)
 await page.getByRole('button',{name:'复制后编辑',exact:true}).click();await body.fill('引用稿的新正文');await page.getByRole('button',{name:'保存正文',exact:true}).click();await page.getByText('已保存',{exact:true}).waitFor()
 state=await page.evaluate(()=>window.variantFixture.state());assert.equal(state.catalog.nodes[0].variants[0].text,'原稿\r\n尾\r\n后来改稿');assert.equal(state.catalog.nodes[0].variants[1].reference,false)
 await body.fill('未提交草稿');await page.getByRole('button',{name:'模拟原生关窗',exact:true}).click();await page.getByRole('dialog',{name:'保留未保存变体'}).waitFor();await page.getByRole('button',{name:'继续编辑',exact:true}).click();assert.equal(await body.inputValue(),'未提交草稿')
 await body.dispatchEvent('compositionstart');await page.getByRole('button',{name:'模拟原生关窗',exact:true}).click();assert.equal(await page.getByRole('dialog').count(),0);await body.dispatchEvent('compositionend')
 await page.getByRole('button',{name:'返回作品',exact:true}).click();await page.getByRole('button',{name:'放弃修改…',exact:true}).click();await page.getByRole('button',{name:'确认放弃并继续',exact:true}).click();await page.getByRole('button',{name:'重新打开',exact:true}).click();await body.waitFor()
 assert.equal(await body.inputValue(),'原稿\n尾\n后来改稿');assert.deepEqual(errors,[])
 console.log('PASS variants React flow: lost receipt, changed draft, CRLF, reference COW, native-close guard, composition and reopen')
}finally{await browser.close();await server.close()}
