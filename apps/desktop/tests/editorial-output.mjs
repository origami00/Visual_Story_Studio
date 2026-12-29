// P0-06-EXPORT-REVIEW. Continue the Windows editorial trial from the third
// review page. Only the app may publish, via its real folder picker and UI.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { lstat, readFile, readdir, realpath } from 'node:fs/promises'
import { basename, isAbsolute, join } from 'node:path'

const group = '远山'
const names = ['001-封港前.txt', '002-回航.txt', '003-回航.txt']
const order = [1, 3, 2]
const pathKey = path => path.replace(/^\\\\\?\\/, '').toLowerCase()
const by = (root, role, name) => root.getByRole(role, { name, exact:true })

async function identity(path, directory) {
  const stat = await lstat(path, {bigint:true})
  assert.ok(!stat.isSymbolicLink())
  assert.equal(pathKey(await realpath(path)), pathKey(path))
  assert.ok(directory ? stat.isDirectory() : stat.isFile() && stat.nlink === 1n)
  return String(stat.dev) + '/' + stat.ino
}

export async function verifyEditorialOutput(ctx, chapters) {
  const {root, exportsDir, evidence, page} = ctx
  assert.equal(evidence.mode, 'editorial')
  assert.ok(isAbsolute(root))
  assert.equal(basename(root), 'vss-writing-' + evidence.exercise)
  assert.equal(exportsDir, join(root, '副本'))
  await ctx.verifyFixture()
  const folderId = await identity(exportsDir, true)
  assert.deepEqual(await readdir(exportsDir), [])
  assert.deepEqual(chapters.map(c => c.title), ['封港前', '回航', '回航'])
  assert.ok(chapters.every(c => c.id && typeof c.text === 'string' && c.text))
  assert.equal(new Set(chapters.map(c => c.id)).size, 3)
  const selected = order.map(i => chapters[i - 1])
  const expected = selected.map(c => Buffer.from([group, c.title, c.text].join('\n\n'), 'utf8'))

  const modal = by(page, 'dialog', '导出作品')
  const button = name => by(modal, 'button', name)
  const start = button('开始导出')
  const summary = modal.getByTestId('export-summary')
  const sourceHash = await summary.getAttribute('data-source-hash')
  assert.match(sourceHash, /^[0-9a-f]{64}$/)
  assert.equal(await summary.getAttribute('data-group'), group)
  await modal.getByText('尚未选择文件夹', {exact:true}).waitFor()
  assert.ok(await start.isDisabled())

  // These three short chapters each fit on a single review page. Use the
  // editor's saved text as the independent oracle, even for the two namesakes.
  const rows = by(modal, 'listbox', '按交稿顺序核对').getByRole('option')
  const reviewed = []
  for (const index of [2, 0, 1]) {
    const row = rows.nth(index)
    if (index !== 2) await row.click()
    assert.equal(await row.getAttribute('aria-selected'), 'true')
    assert.ok((await row.locator('small').textContent()).startsWith('原第 ' + order[index] + ' 章 ·'))
    assert.equal(await modal.getByTestId('export-review-file').textContent(), group + '\\' + names[index])
    const text = modal.getByTestId('export-review-text')
    await text.waitFor({timeout:90000})
    assert.equal(await by(modal, 'navigation', '本章片段').getByRole('status').textContent(), '1 / 1')
    reviewed[index] = Buffer.from(await text.textContent(), 'utf8')
    assert.deepEqual(reviewed[index], expected[index], names[index] + ' review differs from the saved manuscript')
  }
  await button('返回设置').click()
  assert.equal(await button('自选章节').getAttribute('aria-pressed'), 'true')
  const ordered = button('仅看导出顺序')
  if (await ordered.getAttribute('aria-pressed') !== 'true') await ordered.click()
  const boxes = modal.locator('input[data-chapter-id]:checked')
  assert.deepEqual(await boxes.evaluateAll(nodes => nodes.map(n => n.dataset.chapterId)), selected.map(c => c.id))
  assert.equal(await by(modal, 'combobox', '导出格式').inputValue(), 'txt')
  assert.equal(await by(modal, 'combobox', '正文换行符').inputValue(), 'original')
  for (const name of ['每章单独成文件', '作品名', '章节名']) assert.ok(await by(modal, 'checkbox', name).isChecked())
  for (const name of ['补齐首行缩进', '写入 UTF-8 BOM']) assert.ok(!await by(modal, 'checkbox', name).isChecked())

  const choose = button('选择文件夹')
  await ctx.folderDialog(choose, '选择作品导出文件夹', exportsDir)
  await choose.and(modal.locator(':enabled')).waitFor({timeout:60000})
  const destination = modal.locator('.export-destination .export-path[title]')
  await destination.waitFor()
  assert.equal(pathKey(await destination.textContent()), pathKey(exportsDir))
  // A new destination invalidates the preview. Refuse conflicts, changed
  // source or a redirected/nonempty directory before the only write click.
  await modal.locator('[data-testid=export-summary][data-source-hash]').waitFor({timeout:90000})
  assert.equal(await summary.getAttribute('data-source-hash'), sourceHash)
  assert.equal(await summary.getAttribute('data-group'), group)
  assert.deepEqual(await modal.getByTestId('export-files').locator('li').allTextContents(), names)
  assert.equal(await modal.locator('.export-conflict, .export-error').count(), 0)
  assert.ok(await start.isEnabled())
  await ctx.verifyFixture()
  assert.equal(await identity(exportsDir, true), folderId)
  assert.deepEqual(await readdir(exportsDir), [])
  await start.click()

  const done = by(modal, 'heading', '导出完成')
  await done.or(modal.getByRole('alert')).first().waitFor({timeout:120000})
  assert.ok(await done.isVisible(), 'Export failed: ' + (await modal.getByRole('alert').allTextContents()).join(' '))
  assert.ok(await button('打开所在文件夹').isEnabled())
  const receipt = modal.locator('.export-receipt')
  assert.equal(await receipt.locator('.export-backup').count(), 0)
  const target = join(exportsDir, group)
  assert.equal(pathKey(await receipt.locator('.export-path').textContent()), pathKey(target))
  await ctx.verifyFixture()
  assert.equal(await identity(exportsDir, true), folderId)
  assert.deepEqual(await readdir(exportsDir), [group])
  const groupId = await identity(target, true)
  assert.deepEqual((await readdir(target)).sort(), names)
  const files = []
  for (const [index, name] of names.entries()) {
    // Build paths only from the fixed fixture names, never from UI values.
    const path = join(target, name)
    const fileId = await identity(path, false)
    const data = await readFile(path)
    assert.equal(await identity(path, false), fileId)
    assert.deepEqual(data, expected[index], name + ' does not match the ordered UTF-8 manuscript')
    assert.deepEqual(data, reviewed[index], name + ' differs from the reviewed text')
    files.push({name, chapter:order[index], bytes:data.length, sha256:createHash('sha256').update(data).digest('hex')})
  }
  assert.equal(await identity(target, true), groupId)
  assert.equal(await identity(exportsDir, true), folderId)
  const bytes = files.reduce((n, file) => n + file.bytes, 0)
  const totals = /^已写入\s*(\d+)\s*个文件，共\s*([\d.,\s]+)\s*字节。$/.exec(await receipt.locator('p').first().textContent())
  assert.ok(totals, 'Missing file count or byte total in export receipt')
  assert.equal(Number(totals[1]), files.length)
  assert.equal(Number(totals[2].replace(/\D/g, '')), bytes)
  await button('关闭').click()
  await modal.waitFor({state:'hidden'})
  return {group, sourceHash, count:files.length, bytes, files}
}
