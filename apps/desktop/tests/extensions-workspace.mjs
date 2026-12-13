// Exercises the production React workspace with synthetic command replies.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {chromium} from 'playwright'
import {createServer} from 'vite'

const manifest = JSON.parse(await readFile(new URL('./extensions-review.vss-extension.json', import.meta.url)))
const format = {...manifest, extensionId: 'org.example.vss-format', version: '1.1.0', name: '文本排版',
  action: {kind: 'formatPreview', heading: 'markdown', normalizeLineEndings: true}}
const reviewDigest = 'a'.repeat(64)
const formatDigest = 'b'.repeat(64)
const formatted = '# 合成章节\n\n合成文本'
let catalog = {revision: 0, entries: []}
let selection
let nextManifest = manifest
let pendingPreview
let failPreview = false
let unknownChange
let lostInstallId
let installRetried = false
let exported = false
let previewCalls = 0

function reply(entry) {
  catalog.entries = catalog.entries.filter(row => row.manifest.extensionId !== entry.manifest.extensionId)
  catalog.entries.push(entry)
  catalog.revision++
  return catalog
}

async function invoke(command, payload) {
  switch (command) {
    case 'extension_list': return catalog
    case 'extension_inspect': {
      selection = {selection: 'selected-by-native', fileName: 'synthetic.vss-extension.json',
        manifest: nextManifest, manifestSha256: nextManifest === manifest ? reviewDigest : formatDigest}
      return selection
    }
    case 'extension_release':
      assert.equal(payload.token, 'selected-by-native')
      selection = undefined
      return
    case 'extension_install': {
      assert.equal(payload.token, selection?.selection)
      assert.equal(payload.manifestSha256, selection.manifestSha256)
      if (payload.commandId === lostInstallId) {
        installRetried = true
        return catalog
      }
      assert.match(payload.commandId, /^[\da-f-]{36}$/)
      assert.equal(payload.expectedRevision, catalog.revision)
      const {manifest, manifestSha256} = selection
      reply({manifest, manifestSha256, enabled: false, compatible: true})
      if (catalog.revision === 1) {
        lostInstallId = payload.commandId
        throw new Error('EXTENSION_STORAGE_UNAVAILABLE')
      }
      return catalog
    }
    case 'extension_change': {
      const {expectedRevision, commandId, edit} = payload.request
      assert.equal(expectedRevision, catalog.revision)
      assert.match(commandId, /^[\da-f-]{36}$/)
      const target = catalog.entries.find(row => row.manifest.extensionId === edit.extensionId)
      assert.equal(target.manifestSha256, edit.manifestSha256)
      if (edit.kind === 'remove') {
        catalog.entries = catalog.entries.filter(row => row !== target)
        catalog.revision++
        return catalog
      }
      assert.equal(edit.kind, 'setEnabled')
      assert.deepEqual(edit.approvedCapabilities, edit.enabled ? ['readSavedChapter'] : [])
      if (unknownChange) {
        unknownChange = false
        throw new Error('EXTENSION_PERMISSION_DENIED')
      }
      return reply({...target, enabled: edit.enabled})
    }
    case 'extension_preview': {
      previewCalls++
      const {projectId, documentId, chapterId, documentRevision, registryRevision, extensionId, manifestSha256} = payload.request
      assert.deepEqual(Object.keys(payload.request).sort(),
        ['chapterId','documentId','documentRevision','extensionId','manifestSha256','projectId','registryRevision'])
      assert.deepEqual([projectId, documentId, chapterId], ['project-synthetic', 'document-synthetic', 'chapter-synthetic'])
      assert.ok([3, 4].includes(documentRevision))
      assert.equal(registryRevision, catalog.revision)
      const entry = catalog.entries.find(row => row.manifest.extensionId === extensionId)
      assert.ok(entry.enabled)
      assert.equal(manifestSha256, entry.manifestSha256)
      if (failPreview) {
        failPreview = false
        throw new Error('EXTENSION_DOCUMENT_CHANGED')
      }
      if (pendingPreview) await pendingPreview
      const output = entry.manifest.action.kind === 'review'
        ? {kind: 'review', truncated: false, findings: [{ruleId: 'placeholder', severity: 'warning', label: '核对占位字样',
          line: 2, column: 3, characters: 2, excerpt: '<script>合成待补</script>'}]}
        : {kind: 'formatted', text: formatted}
      return {projectId, documentId, chapterId, documentRevision, extensionId, manifestSha256, chapterTitle: '合成章节', output}
    }
    case 'export_draft':
      assert.deepEqual(payload, {title: '合成章节（扩展预览）', text: formatted})
      exported = true
      return 'synthetic.txt'
    default: throw new Error('unexpected command ' + command)
  }
}

const server = await createServer({configFile: false, logLevel: 'error',
  server: {host: '127.0.0.1', port: 0, watch: null},
  plugins: [{name: 'extensions-fixture', configureServer(server) {
    server.middlewares.use('/extensions-test', (_req, res) => {
      res.setHeader('Content-Type', 'text/html; charset=utf-8')
      res.end('<!doctype html><html lang="zh-CN"><meta charset="utf-8"><div id="root"></div><script type="module" src="/tests/extensions-fixture.tsx"></script></html>')
    })
  }}]})
let browser
try {
  await server.listen()
  browser = await chromium.launch({executablePath: process.env.CHROMIUM_PATH || '/usr/bin/chromium', headless: true})
  const page = await browser.newPage({viewport: {width: 1120, height: 800}})
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.exposeFunction('extensionFixtureInvoke', async (command, payload) => {
    try { return {result: await invoke(command, payload)} }
    catch (error) { return {error: error.message} }
  })
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {async invoke(command, payload) {
      const response = await window.extensionFixtureInvoke(command, payload)
      if (response.error) throw response.error
      return response.result
    }}
  })
  const button = name => page.getByRole('button', {name, exact: true})
  const heading = name => page.getByRole('heading', {name, exact: true})
  const dirty = async value => await page.locator('.studio[data-dirty="' + value + '"]').waitFor()
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port + '/extensions-test')
  await page.getByText('暂无扩展。可选择本地声明文件安装。').waitFor()
  await button('选择扩展声明').click()
  await heading('安装扩展').waitFor()
  await dirty(true)
  assert.equal(await button('关闭').isDisabled(), true)
  await button('取消').click()
  await dirty(false)
  assert.equal(catalog.revision, 0)
  await button('选择扩展声明').click()
  await heading('安装扩展').waitFor()
  await button('确认安装').click()
  await page.getByRole('alert').waitFor()
  assert.equal(catalog.entries[0].enabled, false)
  await button('确认安装').click()
  await page.getByText('已安装。启用时需要确认读取权限。').waitFor()
  assert.equal(installRetried, true)
  assert.equal(await button('运行预览').isDisabled(), true)
  await button('启用').click()
  assert.equal(await button('授权并启用').isDisabled(), true)
  await page.getByLabel('允许此版本读取当前已保存的单个章节').check()
  unknownChange = true
  await button('授权并启用').click()
  await page.getByRole('alert').waitFor()
  assert.equal(catalog.entries[0].enabled, false)
  await button('授权并启用').click()
  await page.getByText('已启用扩展。').waitFor()
  assert.equal(await button('运行预览').isDisabled(), true)
  await button('更换当前保存版本').click()
  failPreview = true
  await button('运行预览').click()
  await page.getByText('章节或保存版本已变化。请刷新到当前正文后重试。').waitFor()

  let finishPreview
  pendingPreview = new Promise(resolve => { finishPreview = resolve })
  await button('运行预览').click()
  await dirty(true)
  await button('更换当前保存版本').click()
  finishPreview()
  pendingPreview = undefined
  await dirty(false)
  assert.equal(await heading('预览 · 合成章节').count(), 0)
  await button('运行预览').click()
  await heading('预览 · 合成章节').waitFor()
  assert.equal(await page.getByText('<script>合成待补</script>', {exact: true}).count(), 1)
  await button('关闭').click()
  await button('打开扩展').click()
  await button('停用').waitFor()
  await button('运行预览').click()
  await heading('预览 · 合成章节').waitFor()
  await button('停用').click()
  await page.getByText('已停用扩展。').waitFor()
  assert.equal(await heading('预览 · 合成章节').count(), 0)
  assert.equal(await button('运行预览').isDisabled(), true)
  await button('移除').click()
  await button('确认移除').click()
  await page.getByText('已移除扩展。').waitFor()
  assert.equal(catalog.entries.length, 0)

  nextManifest = format
  await button('选择扩展声明').click()
  await button('确认安装').click()
  await button('启用').click()
  await page.getByLabel('允许此版本读取当前已保存的单个章节').check()
  await button('授权并启用').click()
  await button('运行预览').click()
  assert.equal(await page.getByLabel('格式化文本预览').inputValue(), formatted)
  assert.equal(exported, false)
  await button('另存预览 TXT').click()
  await page.getByRole('status').getByText('已另存 TXT。').waitFor()
  assert.equal(exported, true)
  await page.setViewportSize({width: 390, height: 710})
  assert.equal(await page.locator('.ext-workspace').evaluate(el => el.scrollWidth <= el.clientWidth), true)
  assert.equal(previewCalls, 5)
  assert.deepEqual(errors, [])
  console.log('Extensions UI: native selection, lost response, explicit grant, saved chapter, stale rejection, reopen, revoke, remove, and export passed')
} finally {
  await browser?.close()
  await server.close()
}
