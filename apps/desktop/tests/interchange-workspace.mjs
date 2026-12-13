// Synthetic native command fixture for the production exchange workspace.
import assert from 'node:assert/strict'
import {chromium} from 'playwright'
import {createServer} from 'vite'

const active = {projectId: 'project-synthetic', workId: 'work-synthetic', documentId: 'document-synthetic'}
const hash = '4'.repeat(64)
const calls = []
let chosen
let preview
let changed = false
let imports = 0
let failed = false
let importCommand
let published = false
const fixture = {kind: 'screenplay', projectId: active.projectId, workId: active.workId,
  documentId: 'document-imported', revision: 1, title: '桥上的灯（副本）', lines: []}

async function invoke(command, payload) {
  calls.push(command)
  switch (command) {
    case 'inspect_screenplay_exchange':
      assert.deepEqual(payload, {projectId: active.projectId})
      if (changed) throw new Error('INTERCHANGE_UNSUPPORTED')
      chosen = 'local-file-authority'
      return {token: chosen, source: {format: 'fdx', fileName: '合成.fdx', sha256: hash},
        suggestedTitle: '桥上的灯', paragraphCount: 15, sceneCount: 3,
        sample: [{kind: 'action', text: '<script>合成动作</script>'}], warnings: ['字体与修订标记保留在源文件中。']}
    case 'release_screenplay_exchange':
      if (payload.token === chosen) chosen = undefined
      if (payload.token === preview) preview = undefined
      return
    case 'import_screenplay_exchange': {
      const {request} = payload
      assert.deepEqual({...request, commandId: '[id]'}, {projectId: active.projectId, workId: active.workId,
        token: chosen, sourceSha256: hash, title: fixture.title, commandId: '[id]'})
      assert.match(request.commandId, /^[\da-f-]{36}$/)
      if (failed) {
        assert.equal(request.commandId, importCommand)
        return fixture
      }
      imports++
      importCommand = request.commandId
      failed = true
      throw new Error('INTERCHANGE_IO')
    }
    case 'preview_screenplay_exchange': {
      const request = payload.request
      assert.deepEqual(request, {...active, revision: changed ? 6 : 5, format: 'fdx'})
      preview = 'fresh-preview-' + request.revision
      return {token: preview, fileName: '合成.fdx', sample: '<FinalDraft>合成文本</FinalDraft>',
        truncated: false, warnings: ['专业软件可能使用不同分页。']}
    }
    case 'publish_screenplay_exchange':
      assert.deepEqual(payload, {projectId: active.projectId, token: preview})
      if (!changed) throw new Error('请选择项目目录之外的文件夹，避免混入项目数据。')
      published = true
      return '合成.fdx'
    default: throw new Error('unexpected command ' + command)
  }
}

const server = await createServer({configFile: false, logLevel: 'error',
  server: {host: '127.0.0.1', port: 0, watch: null},
  plugins: [{name: 'interchange-fixture', configureServer(server) {
    server.middlewares.use('/interchange-test', (_req, res) => {
      res.setHeader('Content-Type', 'text/html; charset=utf-8')
      res.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/interchange-fixture.tsx"></script></html>')
    })
  }}]})
let browser
try {
  await server.listen()
  browser = await chromium.launch({headless: true, executablePath: process.env.CHROMIUM_PATH || '/usr/bin/chromium'})
  const page = await browser.newPage({viewport: {width: 1100, height: 750}})
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.exposeFunction('interchangeFixtureInvoke', async (command, payload) => {
    try { return {result: await invoke(command, payload)} }
    catch (error) { return {error: error.message} }
  })
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {async invoke(command, payload) {
      const response = await window.interchangeFixtureInvoke(command, payload)
      if (response.error) throw response.error
      return response.result
    }}
  })
  const button = name => page.getByRole('button', {name, exact: true})
  const heading = name => page.getByRole('heading', {name, exact: true})
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port + '/interchange-test')
  await button('选择剧本文件').click()
  await heading('导入预览').waitFor()
  await page.getByText('<script>合成动作</script>', {exact: true}).waitFor()
  assert.equal(await button('关闭').isDisabled(), true)
  assert.equal(imports, 0)
  await button('放弃预览').click()
  await heading('导入预览').waitFor({state: 'hidden'})
  await button('选择剧本文件').click()
  await page.getByLabel('独立剧本标题').fill(fixture.title)
  await button('创建独立剧本').click()
  await page.getByRole('alert').waitFor()
  assert.equal(await page.locator('[data-opened]').textContent(), '')
  await button('创建独立剧本').click()
  await page.getByText('已创建独立剧本《桥上的灯（副本）》。').waitFor()
  assert.equal(await page.locator('[data-opened]').textContent(), fixture.documentId)
  assert.equal(imports, 1)

  await button('导出剧本').click()
  await page.getByLabel('交换格式').selectOption('fdx')
  await button('生成导出预览').click()
  assert.equal(await page.getByLabel('导出文本样本').inputValue(), '<FinalDraft>合成文本</FinalDraft>')
  assert.equal(published, false)
  await button('选择文件夹并另存').click()
  await page.getByRole('alert').waitFor()
  assert.equal(published, false)
  await button('切换原稿版本').click()
  await heading('导出预览 · 合成.fdx').waitFor({state: 'hidden'})
  changed = true
  await button('生成导出预览').click()
  await button('选择文件夹并另存').click()
  await page.getByText('已创建 合成.fdx').waitFor()
  assert.equal(published, true)
  assert.equal(calls.filter(command => command === 'publish_screenplay_exchange').length, 2)
  await page.setViewportSize({width: 390, height: 690})
  assert.equal(await page.locator('.ix-workspace').evaluate(el => el.scrollWidth <= el.clientWidth), true)
  await button('导入剧本').click()
  await button('选择剧本文件').click()
  await page.getByText('不能读取此种文档或结构。请选择支持的 Fountain 或 Final Draft 剧本。').waitFor()
  assert.deepEqual(errors, [])
  console.log('Screenplay exchange UI: native preview, explicit import, command retry, version scope, export confirmation and narrow layout passed')
} finally {
  await browser?.close()
  await server.close()
}
