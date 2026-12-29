// Block local optional components. A real SQLite writer remains
// mounted throughout, with an independent queue and native undo selection.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'

const reader = /\/ContinuousReader(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u
const proof = /\/ProofDialog(?:-[\w-]+\.js|\.tsx)(?:\?|$)/u

await runStudio(async ({page,open,commands}) => {
  const area = page.locator('textarea.prose')
  const button = name => page.getByRole('button',{name,exact:true})
  const check = page.getByRole('dialog',{name:'文稿校对',exact:true})
  const entry = page.getByRole('region',{name:'主阅读区',exact:true})
  const startProof = async () => {
    await area.focus()
    await page.keyboard.press('F3')
    const query = page.getByRole('textbox',{name:'查找命令'})
    await query.fill('文稿校对')
    await query.press('Enter')
  }
  const sample = '船舱里只剩一盏风灯。【待补】'
  const stable = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
  const selection = () => area.evaluate(el => [el.selectionStart,el.selectionEnd])
  const tools = await page.evaluate(() => performance.getEntriesByType('resource').map(e => e.name))
  assert.deepEqual(tools.filter(url => reader.test(url) || proof.test(url)), [])
  await area.fill(sample)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  // Fail imports in a fresh renderer; an earlier success must not mask them.
  // A built entry can fetch the same JS both as a module preload and as a
  // dynamic import. Block both paths until we explicitly restore delivery.
  const blocked = []
  const refuse = route => {
    blocked.push(route.request().url())
    return route.abort('failed')
  }
  await page.route(reader,refuse)
  await page.route(proof,refuse)
  await open()
  await area.evaluate(el => el.setSelectionRange(1,4))
  await button('阅读作品').click()
  await page.getByRole('alert').filter({hasText:'阅读区未能加载'}).waitFor()
  await button('返回写作').click()
  await area.waitFor()
  await stable()
  assert.deepEqual(await selection(),[1,4])
  await startProof()
  const failure = page.getByRole('dialog',{name:'工具未能打开'})
  await failure.getByRole('alert').filter({hasText:'文稿校对'}).waitFor()
  await failure.getByRole('button',{name:'返回写作区'}).click()
  await failure.waitFor({state:'detached'})
  assert.ok(blocked.some(url => reader.test(url)) && blocked.some(url => proof.test(url)))
  await page.unroute(reader,refuse)
  await page.unroute(proof,refuse)
  assert.deepEqual(await selection(),[1,4])
  assert.equal(await area.inputValue(),sample)
  await area.press('Control+End')
  await page.keyboard.insertText('后来。')
  await area.press('Control+z')
  assert.equal(await area.inputValue(),sample)
  await area.press('Control+s')
  await page.locator('.save-state.clean').waitFor()
  console.log('Passed unavailable reader and proofreading tool, retained selection, undo and save')

  await open()
  await area.evaluate(el => { el.setSelectionRange(2,6,'backward') })
  await page.evaluate(() => {
    const Worker = window.Worker
    window.scanMode = 'fail'
    window.stops = 0
    window.Worker = function(url, options) {
      if (!String(url).includes('proof.worker') || window.scanMode === 'normal') return new Worker(url, options)
      if (window.scanMode === 'fail') throw new DOMException('Simulated worker delivery failure')
      return {
        postMessage() {
          const respond = this.onmessage
          window.late = () => respond({data:{hits:[], limited:false}})
        },
        terminate() { window.stops++ },
      }
    }
  })
  await startProof()
  await check.getByText('检查中断').waitFor()
  assert.equal(await button('定位到正文').count(),0)
  await page.evaluate(() => { window.scanMode = 'pause' })
  await button('重新检查').click()
  await page.waitForFunction(() => !!window.late)
  await page.evaluate(() => { window.scanMode = 'normal' })
  const filter = check.getByLabel('校对类别')
  await filter.selectOption('placeholder')
  await check.getByText('1 处待核对').waitFor()
  await page.evaluate(() => window.late())
  await stable()
  assert.equal(await check.locator('mark').textContent(),'【待补】')
  await page.evaluate(() => { window.scanMode = 'pause'; window.late = undefined })
  await filter.selectOption('punctuation')
  await page.waitForFunction(() => !!window.late)
  await button('结束校对').click()
  await check.waitFor({state:'detached'})
  await page.evaluate(() => { window.scanMode = 'normal'; window.late() })
  await stable()
  assert.equal(await page.evaluate(() => window.stops),2)
  assert.equal(await check.count(),0)
  assert.deepEqual(await selection(),[2,6])
  assert.equal(await area.evaluate(el => el.selectionDirection),'backward')
  assert.equal(await area.inputValue(),sample)
  await startProof()
  await check.getByText('1 处待核对').waitFor()
  await button('结束校对').click()
  assert.equal(commands.includes('change_annotation'),false)
  console.log('Passed interrupted worker, retry, stale responses after a filter switch and after close, and fresh real worker')
}, {timeoutMs:18000})
