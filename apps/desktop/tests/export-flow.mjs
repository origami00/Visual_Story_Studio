// P0-06-EXPORT / G01. Exercise the actual Windows UI and disk publication.
// writing-smoke creates a fresh root, process and WebView2. No direct IPC,
// application database writes, test fixtures imported from disk or UI mocks.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { lstat, mkdir, readFile, readdir, realpath, writeFile } from 'node:fs/promises'
import { basename, join } from 'node:path'
import { readDisk } from './history-flow.mjs'

const sha = value => createHash('sha256').update(value).digest('hex')
const by = (container, role, name) => container.getByRole(role, { name, exact: true })
const dialog = ctx => by(ctx.page, 'dialog', '导出作品')
const folderTitle = '选择作品导出文件夹'
const clean = ctx => ctx.page.locator('.save-state.clean:enabled').waitFor({ timeout: 60000 })
const selected = ctx => ctx.page.locator('.chapter-select[aria-pressed=true]')
const fields = ({ title, text }) => ({ title, text })
const extensions = { txt: 'txt', markdown: 'md', docx: 'docx', html: 'html', epub: 'epub', pdf: 'pdf' }

function sourceHash(book, chapters) {
  const hash = createHash('sha256')
  function append(value) {
    const size = Buffer.alloc(8)
    size.writeBigUInt64LE(BigInt(Buffer.byteLength(value)))
    hash.update(size).update(value, 'utf8')
  }
  for (const value of [book.id, book.title, book.documentId, String(book.revision)]) append(value)
  for (const chapter of chapters) {
    for (const value of [chapter.id, chapter.title, chapter.text]) append(value)
  }
  return hash.digest('hex')
}

async function save(ctx, text) {
  await ctx.draft().fill(text)
  await ctx.page.keyboard.press('Control+s')
  await clean(ctx)
  assert.equal(await ctx.draft().inputValue(), text)
}

async function chapterAction(ctx, title, action) {
  await ctx.chapterMenu(title)
  await by(ctx.page, 'menuitem', action).click()
}

async function confirmChapter(ctx, name, title) {
  const modal = ctx.page.getByRole('dialog').filter({ has: ctx.button(name) })
  if (title !== undefined) await by(modal, 'textbox', '章节名称').fill(title)
  await by(modal, 'button', name).click()
  await modal.waitFor({ state: 'hidden', timeout: 60000 })
}

async function addChapter(ctx, title, text) {
  // Let the next chapter creation flush the previous input. Wait for the new
  // blank editor, including when adjacent chapters have the same title.
  const previous = await selected(ctx).getAttribute('data-chapter-id')
  await ctx.page.keyboard.press('Control+Shift+n')
  await confirmChapter(ctx, '创建章节', title)
  await selected(ctx).and(ctx.chapter(title)).waitFor()
  const id = await selected(ctx).getAttribute('data-chapter-id')
  assert.ok(id && id !== previous)
  assert.equal(await ctx.draft().getAttribute('data-document'), id)
  assert.equal(await ctx.draft().inputValue(), '')
  await ctx.draft().fill(text)
  return { id, title, text }
}

async function prepareHistory(ctx, original) {
  const test = id => ctx.page.getByTestId(id)
  await test('open-history').click()
  await test('history-pane').waitFor()
  async function nameVersion(name) {
    await test('history-name').click()
    const modal = by(ctx.page, 'dialog', '创建命名版本')
    await modal.getByTestId('name-input').fill(name)
    await modal.getByTestId('history-confirm').click()
    await modal.waitFor({ state: 'hidden' })
  }
  const before = '第一校'
  const after = '第二校'
  const alternate = original + '\n仅属于校样，不进入交付稿。'
  await nameVersion(before)
  await save(ctx, alternate)
  await nameVersion(after)
  const saved = await readDisk(ctx)
  const version = name => saved.versions.find(v => v.summary?.name === name)
  assert.equal(version(before)?.snapshot.targetBody.text, original)
  assert.equal(version(after)?.snapshot.targetBody.text, alternate)
  await test('history-filter').selectOption('manual')
  await test('history-row').and(ctx.page.locator('[data-id="' + version(before).id + '"]')).click()
  await ctx.page.waitForFunction(text => document.querySelector('[data-testid=history-preview]')?.textContent === text,
    original, { timeout: 45000 })
  await test('history-restore').click()
  const restore = by(ctx.page, 'dialog', '恢复历史版本')
  await restore.getByTestId('history-confirm').click()
  await restore.waitFor({ state: 'hidden' })
  await clean(ctx)
  assert.equal(await ctx.draft().inputValue(), original)
  const restored = await readDisk(ctx)
  assert.equal(restored.versions.length, saved.versions.length + 2)
  const checkpoint = category => restored.versions.find(v => v.summary?.category === category)
  assert.equal(checkpoint('pre_restore')?.snapshot.targetBody.text, alternate)
  assert.equal(checkpoint('post_restore')?.snapshot.targetBody.text, original)
  await ctx.snap('export-01-restored-version')
  await test('open-history').click()
  await test('history-pane').waitFor({ state: 'hidden' })
}

async function buildWork(ctx, count) {
  const left = '　　潮声入夜。🪶\n\n'
  const right = '𠮷野写下 e\u0301，纸上有 #、<风> & "雨"。  '
  const first = { title: '第一章', text: left + right, id: await selected(ctx).getAttribute('data-chapter-id') }
  assert.ok(first.id)
  await save(ctx, first.text)
  await ctx.draft().press('Control+End')
  await ctx.draft().press('Home')
  assert.equal(await ctx.draft().evaluate(field => field.selectionStart), left.length)
  await ctx.button('从光标拆分').click()
  const cut = '拆分暂存章'
  await confirmChapter(ctx, '拆分章节', cut)
  assert.equal(await ctx.draft().inputValue(), right)
  const cutId = await selected(ctx).getAttribute('data-chapter-id')
  await chapterAction(ctx, cut, '合并到上一章')
  await confirmChapter(ctx, '合并章节')
  assert.equal(await ctx.draft().inputValue(), first.text)
  await prepareHistory(ctx, first.text)
  const moved = await addChapter(ctx, '归帆', '中文，English 0123…\n\t上甲板。\n\n天气晴。\n')
  await chapterAction(ctx, moved.title, '上移')
  await ctx.page.locator('.chapter-select').first().and(ctx.chapter(moved.title)).waitFor()
  await chapterAction(ctx, moved.title, '移入回收站')
  await confirmChapter(ctx, '移入回收站')
  await ctx.button('回收站').click()
  await ctx.button('恢复 ' + moved.title).click()
  await confirmChapter(ctx, '恢复章节')
  assert.equal(await selected(ctx).getAttribute('data-chapter-id'), moved.id)
  assert.equal(await ctx.draft().inputValue(), moved.text)
  await ctx.chapter(first.title).click()
  await selected(ctx).and(ctx.chapter(first.title)).waitFor()
  await ctx.pass('Chapter split, merge, reorder, archive, restore and two named versions with a real restore pair')
  const expected = [moved, first]
  expected.push(await addChapter(ctx, '同一盏灯', '灯一，船上。\n\n\n远方。'))
  expected.push(await addChapter(ctx, '同一盏灯', '灯二，岸边。\n  两个空格。\n'))
  for (let number = 5; number < count; number++) {
    const title = '第' + number + '封信'
    const paragraph = '她从码头望向天边，记下第' + number + '天的潮位。船还未到，收信人已经站在栏杆边了。'
    const text = Array.from({ length: 10 }, (_, n) => '　　' + paragraph.repeat(5) + '（' + (n + 1) + '）').join('\n\n')
    expected.push(await addChapter(ctx, title, text))
    if (number % 20 === 0) console.log('Synthetic chapters created:', number)
  }
  expected.push(await addChapter(ctx, '远岸', '末页 · 007\n\n交付'))
  await ctx.page.keyboard.press('Control+s')
  await clean(ctx)
  assert.equal(expected.length, count)
  assert.deepEqual(await ctx.page.locator('.chapter-select').evaluateAll(rows => rows.map(row => row.dataset.chapterId)),
    expected.map(chapter => chapter.id))
  const archived = { id: cutId, title: cut, text: right }
  return { expected, archived }
}

// Exercise composition inside the WebView, not a physical input method. A
// SQLite lock on this project only forces the normal writer's flush to fail.
async function saveGuard(ctx, last) {
  const start = ctx.page.getByTestId('open-export')
  const cdp = await ctx.page.context().newCDPSession(ctx.page)
  try {
    await ctx.draft().press('Control+End')
    await cdp.send('Input.imeSetComposition', { text: 'gao', selectionStart: 3, selectionEnd: 3 })
    assert.equal(await ctx.draft().inputValue(), last.text + 'gao')
    await start.click()
    assert.equal(await dialog(ctx).count(), 0)
    assert.equal(await ctx.draft().inputValue(), last.text + 'gao')
    await ctx.denyWrites()
    await cdp.send('Input.insertText', { text: '稿' })
    await start.click()
    await ctx.page.locator('.save-state.error:enabled').waitFor({ timeout: 60000 })
    assert.equal(await dialog(ctx).count(), 0)
    assert.equal(await ctx.draft().inputValue(), last.text + '稿')
    const saved = await readDisk(ctx)
    assert.equal(saved.chapters.find(c => c.id === last.id)?.text, last.text)
    assert.deepEqual(await readdir(ctx.exportsDir), [])
    await ctx.snap('export-02-save-blocked')
  } finally {
    await ctx.release()
    await cdp.detach()
  }
  last.text += '稿'
  await start.click()
  await dialog(ctx).waitFor({ timeout: 60000 })
  await ctx.pass('WebView2 composition and a blocked SQLite save prevent export; retry opens after the committed final character')
}

async function readBook(ctx, expected, archived) {
  const disk = await readDisk(ctx)
  assert.equal(disk.works.length, 1)
  assert.equal(disk.documents.length, 1)
  const [[id, title]] = disk.works
  const [[documentId, owner, revision]] = disk.documents
  assert.equal(id, owner)
  assert.equal(title, '潮声')
  const chapters = disk.chapters.filter(chapter => !chapter.archived)
  const inspect = ({ id, title, text }) => ({ id, title, text })
  assert.deepEqual(chapters.map(inspect), expected)
  assert.deepEqual(disk.chapters.filter(chapter => chapter.archived).map(inspect), [archived])
  assert.equal(disk.versions.filter(v => v.summary?.category === 'manual').length, 2)
  for (const kind of ['chapter.split', 'chapter.merge', 'chapter.move', 'chapter.archive', 'chapter.restore', 'history.restore']) {
    assert.equal(disk.receipts.filter(r => r.kind === kind).length, 1, kind)
  }
  return {
    id, title, documentId, revision, chapters, receipts: disk.receipts.length, versions: disk.versions.length,
    historyHash: sha(JSON.stringify([disk.versions, disk.receipts])),
  }
}

function options(fileStem, changes = {}) {
  return {
    format: 'txt', split: false, includeWork: true, includeChapter: true,
    separation: 'blank', indent: false, lineEnding: 'original', bom: false, fileStem, ...changes,
  }
}

async function configure(modal, desired) {
  const check = (name, value) => by(modal, 'checkbox', name).setChecked(value)
  const select = (name, value) => by(modal, 'combobox', name).selectOption(value)
  await select('导出格式', desired.format)
  await by(modal, 'textbox', '文件名').fill(desired.fileStem)
  await check('每章单独成文件', false)
  await check('作品名', desired.includeWork)
  await check('章节名', desired.includeChapter)
  await select('章节分隔', desired.separation)
  await check('补齐首行缩进', desired.indent)
  if (['txt', 'markdown'].includes(desired.format)) await select('正文换行符', desired.lineEnding)
  if (desired.format === 'txt') await check('写入 UTF-8 BOM', desired.bom)
  if (desired.split) await check('每章单独成文件', true)
}

async function chooseScope(modal, book, scope) {
  const click = name => by(modal, 'button', name).click()
  const chapters = book.chapters
  if (scope === 'current') {
    await click('当前章节')
    return chapters.slice(-1)
  }
  if (scope === 'range') {
    await click('连续范围')
    const start = by(modal, 'spinbutton', '起始章序')
    const end = by(modal, 'spinbutton', '结束章序')
    await start.fill('4')
    await end.fill('2')
    assert.ok(await by(modal, 'button', '应用范围').isDisabled())
    assert.ok(await by(modal, 'button', '开始导出').isDisabled())
    await start.fill('2')
    await end.fill('4')
    await click('应用范围')
    return chapters.slice(1, 4)
  }
  if (scope === 'custom') {
    await click('自选章节')
    await click('清空选择')
    assert.ok(await by(modal, 'button', '开始导出').isDisabled())
    const boxes = modal.locator('input[data-chapter-id]')
    const [first, , a, b] = chapters
    assert.equal(a.title, b.title)
    assert.notEqual(a.text, b.text)
    for (const { id } of [a, b, first]) {
      await boxes.and(modal.locator('[data-chapter-id="' + id + '"]')).check()
    }
    await modal.locator('button[data-move=up][data-chapter-id="' + b.id + '"]').click()
    await click('仅看导出顺序')
    assert.deepEqual(await boxes.evaluateAll(inputs => inputs.map(el => el.dataset.chapterId)), [b.id, a.id, first.id])
    return [b, a, first]
  }
  assert.equal(scope, 'whole')
  assert.equal(await by(modal, 'button', '整部作品').getAttribute('aria-pressed'), 'true')
  return chapters
}

function leaf(name) {
  assert.ok(typeof name === 'string' && name.length > 0 && name === basename(name))
  assert.doesNotMatch(name, /[\\/:*?"<>|\u0000-\u001f]|[. ]$/u)
  return name
}

async function local(path, directory) {
  const info = await lstat(path, { bigint: true })
  assert.ok(!info.isSymbolicLink())
  assert.equal((await realpath(path)).toLowerCase(), path.toLowerCase())
  assert.ok(directory ? info.isDirectory() : info.isFile() && info.nlink === 1n)
  return String(info.dev) + '/' + info.ino
}

async function bytes(path) {
  const identity = await local(path, false)
  const value = await readFile(path)
  assert.equal(await local(path, false), identity)
  return value
}

async function preview(modal, book, chapters, settings) {
  const summary = modal.locator('[data-testid=export-summary][data-source-hash]')
  await summary.waitFor({ timeout: 90000 })
  const hash = await summary.getAttribute('data-source-hash')
  assert.equal(hash, sourceHash(book, chapters), 'Preview must hash the selected saved chapters in output order')
  assert.ok((await summary.textContent()).startsWith(chapters.length + ' 章'))
  const group = await summary.getAttribute('data-group')
  if (settings.split) leaf(group)
  else assert.equal(group, null)
  const list = modal.getByTestId('export-files')
  await list.waitFor()
  const names = await list.locator('li').allTextContents()
  assert.equal(names.length, settings.split ? chapters.length : 1)
  assert.equal(new Set(names.map(name => name.toLowerCase())).size, names.length)
  for (const name of names) assert.ok(leaf(name).endsWith('.' + extensions[settings.format]))
  if (!settings.split) assert.equal(names[0], settings.fileStem + '.' + extensions[settings.format])
  const sample = await modal.getByTestId('export-sample').textContent()
  assert.ok(sample.length > 0)
  if (settings.format === 'txt' && !settings.includeWork && !settings.includeChapter && chapters.length === 1) {
    assert.equal(sample, chapters[0].text)
  }
  return { names, group, hash }
}

async function chooseFolder(ctx, modal, path) {
  const choose = by(modal, 'button', '选择文件夹')
  if (path) await local(path, true)
  await ctx.folderDialog(choose, folderTitle, path)
  await choose.and(modal.locator(':enabled')).waitFor({ timeout: 60000 })
  if (path) {
    const destination = modal.locator('.export-destination .export-path[title]')
    await destination.waitFor()
    assert.equal((await destination.textContent()).replace(/^\\\\\?\\/, '').toLowerCase(), path.toLowerCase())
  } else {
    await modal.getByText('尚未选择文件夹', { exact: true }).waitFor()
    assert.ok(await by(modal, 'button', '开始导出').isDisabled())
  }
}

async function closeDialog(modal) {
  await by(modal, 'button', '关闭').click()
  await modal.waitFor({ state: 'hidden' })
}

async function finish(modal) {
  const done = by(modal, 'heading', '导出完成')
  const isPdf = await by(modal, 'combobox', '导出格式').inputValue() === 'pdf'
  const marker = modal.locator('.export-progress span')
  const alert = modal.locator('.export-error')
  await by(modal, 'button', '开始导出').click()
  // Native PDF readiness and printing have a joint 180 s deadline. Report the
  // actual failed stage, including the first error, before the driver times out.
  const deadline = Date.now() + (isPdf ? 195000 : 120000)
  let latest = ''
  while (!await done.isVisible()) {
    if (await alert.count() && !await marker.count() && !await done.isVisible()) {
      throw new Error('Export failed: ' + await alert.first().textContent())
    }
    const text = (await marker.allTextContents()).join(' ')
    if (isPdf && text && text !== latest) console.log('PDF stage', text)
    if (text) latest = text
    if (Date.now() > deadline) throw new Error('Export timed out during ' + latest)
    await new Promise(resolve => setTimeout(resolve, 160))
  }
  assert.ok(await by(modal, 'button', '打开所在文件夹').isEnabled())
}

async function checkDatabase(ctx, expectedHash, label) {
  await ctx.verifyFixture()
  const actual = sha(await bytes(ctx.database))
  assert.equal(actual, expectedHash, 'Export changed the source database at ' + label)
  ctx.evidence.export.disk.push({ label, sha256: actual })
}

// The race happens after a real clean preview. Use the sibling sentinel
// directory, keeping the verifier's output tree free of unrelated files.
// The footer must be operable before Playwright scrolls or clicks a control.
// A CDP override only models layout in a real WebView2, not a second monitor.
async function inspectLayout(ctx, name, simulation = null) {
  const session = simulation && await ctx.page.context().newCDPSession(ctx.page)
  try {
    if (session) await session.send('Emulation.setDeviceMetricsOverride', { ...simulation, mobile: false })
    const layout = await dialog(ctx).evaluate(async panel => {
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))
      const area = panel.getBoundingClientRect()
      const controls = [...panel.querySelectorAll('.export-footer button,.export-footer input,.export-head button')]
      return {
        width: innerWidth, height: innerHeight, scale: devicePixelRatio, theme: panel.closest('.studio').dataset.theme,
        overflow: panel.scrollWidth - panel.clientWidth,
        controls: controls.map(el => {
          const r = el.getBoundingClientRect()
          const hit = document.elementFromPoint(r.x + r.width/2, r.y + r.height/2)
          return { text: el.textContent || el.type, x:r.x, y:r.y, width:r.width, height:r.height,
            inside: r.width>0 && r.height>0 && r.left>=Math.max(area.left,0)-1 &&
              r.right<=Math.min(area.right,innerWidth)+1 && r.top>=Math.max(area.top,0)-1 &&
              r.bottom<=Math.min(area.bottom,innerHeight)+1 && (el===hit || el.contains(hit)) }
        }),
      }
    })
    ;(ctx.evidence.export.layouts ??= []).push({ name, simulation, ...layout })
    if (simulation) await ctx.snap(name)
    assert.ok(layout.controls.some(c => c.text === '开始导出'))
    assert.ok(layout.controls.every(c => c.inside), JSON.stringify(layout))
    assert.ok(layout.overflow <= 1, JSON.stringify(layout))
  } finally {
    if (session) {
      await session.send('Emulation.clearDeviceMetricsOverride')
      await session.detach()
    }
  }
}

async function conflict(ctx, book) {
  const modal = dialog(ctx)
  const folder = join(ctx.root, '已有内容')
  const original = '既有交付稿，未经确认不得覆盖。'
  const settings = options('重名演练', { includeWork: false, includeChapter: false })
  const chapters = await chooseScope(modal, book, 'current')
  await configure(modal, settings)
  await chooseFolder(ctx, modal)
  assert.deepEqual(await readdir(ctx.exportsDir), [])
  const identity = await local(folder, true)
  assert.deepEqual(await readdir(folder), ['unrelated.txt'])
  await chooseFolder(ctx, modal, folder)
  const { names } = await preview(modal, book, chapters, settings)
  const file = join(folder, names[0])
  const start = by(modal, 'button', '开始导出')
  assert.ok(await start.isEnabled())
  assert.equal(await local(folder, true), identity)
  await writeFile(file, original, { flag: 'wx' })
  await start.click()
  await modal.getByRole('alert').first().waitFor({ timeout: 60000 })
  const consent = by(modal, 'checkbox', '确认替换现有文件')
  await consent.waitFor({ timeout: 60000 })
  assert.ok(!await consent.isChecked() && await start.isDisabled())
  assert.equal((await bytes(file)).toString('utf8'), original)
  assert.deepEqual((await readdir(folder)).sort(), ['unrelated.txt', names[0]].sort())
  await inspectLayout(ctx, 'conflict')
  await ctx.snap('export-03-conflict')
  if (ctx.evidence.mode === 'export' || ctx.evidence.mode === 'export-scale') {
    await inspectLayout(ctx, 'export-04-conflict-narrow', {width: 750, height: 510, deviceScaleFactor: 1})
    await inspectLayout(ctx, 'export-05-conflict-zoom', {width: 1180, height: 720, deviceScaleFactor: 2})
  }
  // An old confirmation must not authorize a later query, even for the
  // same name and bytes. Only a new explicit check may enable replacement.
  await consent.check()
  const input = by(modal, 'textbox', '文件名')
  await input.fill('未采用的名称')
  await consent.waitFor({ state: 'hidden' })
  await input.fill(settings.fileStem)
  await consent.waitFor()
  assert.ok(!await consent.isChecked() && await start.isDisabled())
  await consent.check()
  await inspectLayout(ctx, 'replacement-confirmed')
  await finish(modal)
  assert.equal(await local(folder, true), identity)
  assert.equal((await bytes(file)).toString('utf8'), chapters[0].text)
  assert.equal((await bytes(join(folder, 'unrelated.txt'))).toString('utf8'), 'must remain unchanged')
  const files = await readdir(folder)
  const backups = files.filter(name => /^\.vss-export-recovery-.+\.bak$/.test(name))
  assert.equal(backups.length, 1)
  assert.ok((await modal.locator('.export-backup').textContent()).endsWith(backups[0]))
  await ctx.snap('export-06-recovery-path')
  assert.equal(files.length, 3)
  const preserved = await bytes(join(folder, leaf(backups[0])))
  assert.equal(preserved.toString('utf8'), original)
  ctx.evidence.export.replacement = { recovery: backups[0], originalSha256: sha(preserved), finalSha256: sha(chapters[0].text) }
  await closeDialog(modal)
  await ctx.pass('Cancelled native folder choice and a late name conflict preserve existing data; fresh consent replaces only the synthetic file and retains a recovery copy')
}

async function openDialog(ctx, shortcut = false) {
  if (shortcut) await ctx.page.keyboard.press('Control+Shift+e')
  else await ctx.page.getByTestId('open-export').click()
  const modal = dialog(ctx)
  await modal.waitFor({ timeout: 60000 })
  assert.equal(await by(modal, 'textbox', '文件名').inputValue(), '')
  assert.ok(await by(modal, 'button', '开始导出').isDisabled())
  return modal
}

// Arm the observer before pressing Start so an IPC round-trip to the test
// driver cannot miss a fast render. It clicks the same Cancel button once,
// after actual progress, without intercepting the invoke or its response.
async function cancelLargeJob(ctx, book) {
  const modal = await openDialog(ctx)
  const path = join(ctx.root, '取消演练')
  await ctx.verifyFixture()
  await mkdir(path)
  await configure(modal, options('不应发布', { split: true, format: 'docx' }))
  await chooseFolder(ctx, modal, path)
  const summary = modal.locator('[data-testid=export-summary][data-source-hash]')
  await summary.waitFor({ timeout: 90000 })
  assert.equal(await summary.getAttribute('data-source-hash'), sourceHash(book, book.chapters))
  assert.ok((await summary.textContent()).includes(book.chapters.length + ' 个文件'))
  const progress = await by(modal, 'button', '开始导出').evaluate(start => new Promise((resolve, reject) => {
    const panel = start.closest('dialog')
    const observer = new MutationObserver(() => {
      const bar = panel.querySelector('progress[value]')
      const cancel = [...panel.querySelectorAll('button:enabled')].find(button => button.textContent === '取消导出')
      if (!bar || !cancel || bar.value >= bar.max) return
      observer.disconnect()
      clearTimeout(timer)
      const position = { completed: bar.value, total: bar.max }
      cancel.click()
      resolve(position)
    })
    const timer = setTimeout(() => {
      observer.disconnect()
      reject(new Error('No cancellable progress observed during the real export'))
    }, 30000)
    observer.observe(panel, { childList: true, attributes: true, subtree: true, characterData: true })
    start.click()
  }))
  await modal.getByRole('alert').filter({ hasText: '取消' }).waitFor({ timeout: 90000 })
  await by(modal, 'button', '开始导出').and(modal.locator(':enabled')).waitFor({ timeout: 60000 })
  assert.deepEqual(await readdir(path), [])
  ctx.evidence.export.cancel = progress
  await ctx.snap('export-cancelled')
  await closeDialog(modal)
  await ctx.pass('Cancelled a real multi-file DOCX export before publication; no staging or final files left behind')
}

async function publish(ctx, book, name, scope, settings, folder = ctx.exportsDir) {
  const modal = await openDialog(ctx)
  const chapters = await chooseScope(modal, book, scope)
  await configure(modal, settings)
  const identity = await local(folder, true)
  await chooseFolder(ctx, modal, folder)
  const { names, group, hash } = await preview(modal, book, chapters, settings)
  let reviewed
  if (group) {
    const details = modal.getByTestId('export-files')
    if (!await details.evaluate(el => el.open)) await details.locator('summary').click()
    if (name === 'custom') {
      // The first two selected chapters have identical titles and were
      // reordered. The second review must match the actual second TXT.
      await by(details, 'button', '核对文件 ' + names[1]).click()
      const text = await modal.getByTestId('export-review-text').textContent({ timeout: 90000 })
      assert.equal(text, [book.title, chapters[1].title, chapters[1].text].join('\n\n'))
      assert.equal(await modal.getByTestId('export-review-file').textContent(), group + '\\' + names[1])
      reviewed = Buffer.from(text)
      await ctx.snap('export-review-second')
      await by(modal, 'button', '返回设置').click()
      assert.equal(await modal.getByTestId('export-summary').getAttribute('data-source-hash'), hash)
    }
  }
  await inspectLayout(ctx, name)
  await ctx.snap('export-preview-' + name)
  const started = Date.now()
  await finish(modal)
  const durationMs = Date.now() - started
  assert.equal(await local(folder, true), identity)
  const parent = group ? join(folder, group) : folder
  if (group) {
    await local(parent, true)
    assert.deepEqual((await readdir(parent)).sort(), [...names].sort())
  }
  const files = []
  for (const file of names) {
    const data = await bytes(join(parent, file))
    assert.ok(data.length > 0)
    if (reviewed && file === names[1]) assert.deepEqual(data, reviewed)
    if (name === 'current') assert.deepEqual(data, Buffer.from(chapters[0].text))
    if (settings.format === 'pdf') assert.equal(data.subarray(0, 5).toString('ascii'), '%PDF-')
    const path = [basename(folder), group, file].filter(Boolean).join('/')
    files.push({ path, bytes: data.length, sha256: sha(data) })
  }
  const total = files.reduce((sum, file) => sum + file.bytes, 0)
  const receipt = await modal.locator('.export-receipt p').first().textContent()
  const parts = /已写入\s*(\d+)\s*个文件，共\s*([\d.,\s]+)\s*字节/.exec(receipt)
  assert.ok(parts, 'The receipt must identify both the file count and the total bytes')
  assert.equal(Number(parts[1]), files.length)
  assert.equal(Number(parts[2].replace(/\D/g, '')), total)
  const actual = (await modal.locator('.export-receipt .export-path').textContent()).replace(/^\\\\\?\\/, '')
  assert.equal(actual.toLowerCase(), join(folder, group || names[0]).toLowerCase())
  await ctx.snap('export-receipt-' + name)
  await closeDialog(modal)
  ctx.evidence.export.writes.push({ name, durationMs, sourceHash: hash, count: files.length, bytes: total })
  return { name, options: settings, chapters: chapters.map(fields), files }
}

async function exportPdf(ctx, book, databaseHash) {
  const path = join(ctx.root, '打印稿')
  const settings = options('潮声-打印稿', { format: 'pdf', separation: 'page' })
  const report = {
    schema: 1, exercise: ctx.evidence.exercise, complete: false, work: book.title, options: settings,
    chapters: book.chapters.map(({ id, title, text }) => ({ id, title, text })),
    sourceHash: sourceHash(book, book.chapters), files: [],
  }
  try {
    await ctx.verifyFixture()
    await mkdir(path)
    const output = await publish(ctx, book, 'print', 'whole', settings, path)
    report.files = output.files
    assert.deepEqual(await readdir(path), ['潮声-打印稿.pdf'])
    await checkDatabase(ctx, databaseHash, 'after-pdf')
    report.complete = true
  } catch (error) {
    report.error = String(error.message).slice(0, 800)
    throw error
  } finally {
    await writeFile(join(ctx.root, 'pdf-case.json'), JSON.stringify(report, null, 2), { flag: 'wx' })
    ctx.evidence.pdf = { complete: report.complete, files: report.files }
  }
  await ctx.pass('Native paginated PDF produced separately for independent offline parsing; PDF signature and source database checked')
}

async function verifyOutputTree(ctx, manifest) {
  const paths = new Set()
  const top = new Set()
  for (const item of manifest.cases) {
    for (const file of item.files) {
      const [prefix, name, child] = file.path.split('/')
      assert.equal(prefix, '副本')
      assert.ok(!paths.has(file.path.toLowerCase()))
      paths.add(file.path.toLowerCase())
      top.add(name)
      const folder = child ? join(ctx.exportsDir, name) : ctx.exportsDir
      await local(folder, true)
      const data = await bytes(join(folder, child || name))
      assert.equal(sha(data), file.sha256)
      assert.equal(data.length, file.bytes)
    }
  }
  assert.deepEqual((await readdir(ctx.exportsDir)).sort(), [...top].sort())
}

async function verifyPreferences(ctx) {
  const theme=ctx.page.locator('.studio').first()
  const wasDark=await theme.getAttribute('data-theme')==='dark'
  if (wasDark) {
    await ctx.button('视图').click()
    await by(ctx.page, 'menuitem', '切换浅色主题').click()
    await ctx.page.locator('.studio[data-theme=light]').waitFor()
  }
  await ctx.draft().focus()
  const modal = await openDialog(ctx, true)
  assert.equal(await by(modal, 'combobox', '导出格式').inputValue(), 'epub')
  await modal.getByText('尚未选择文件夹', { exact: true }).waitFor()
  const prefs = await ctx.page.evaluate(() => JSON.parse(localStorage.getItem('vss.writer.export.preferences.v1')))
  const expected = options('', { format: 'epub' })
  delete expected.fileStem
  assert.deepEqual(prefs, expected)
  await modal.locator('[data-testid=export-summary][data-source-hash]').waitFor()
  await inspectLayout(ctx, 'export-light-narrow', { width:790, height:550, deviceScaleFactor:1 })
  const filename = by(modal, 'textbox', '文件名')
  await filename.focus()
  const cdp=await ctx.page.context().newCDPSession(ctx.page)
  try {
    await cdp.send('Input.imeSetComposition',{text:'gao', selectionStart:3, selectionEnd:3})
    await by(modal,'button','关闭').click()
    assert.equal(await filename.inputValue(), 'gao')
    assert.ok(await modal.isVisible())
    await cdp.send('Input.insertText', {text:'稿'})
    assert.equal(await filename.inputValue(), '稿')
  } finally { await cdp.detach() }
  await closeDialog(modal)
  await ctx.page.waitForFunction(()=>document.activeElement?.matches('textarea[data-document]'))
  await ctx.pass('Filename composition cannot be discarded by clicking Close. Keyboard-open returns focus to the editor')
  if (wasDark) {
    await ctx.button('视图').click()
    await by(ctx.page, 'menuitem', '切换深色主题').click()
    await ctx.page.locator('.studio[data-theme=dark]').waitFor()
  }
}

export async function run(ctx) {
  const { mode, exercise } = ctx.evidence
  const scale = mode === 'export-scale'
  const pdfOnly = mode === 'export-pdf'
  const count = scale ? 120 : 5
  assert.equal(basename(ctx.root), 'vss-writing-' + exercise)
  assert.equal(ctx.exportsDir, join(ctx.root, '副本'))
  const evidence = ctx.evidence.export = { disk: [], writes: [], chapters: count, complete: false }
  await ctx.launch()
  await ctx.createProject()
  const { expected, archived } = await buildWork(ctx, count)
  const last = expected.at(-1)
  if (pdfOnly) {
    last.text += '稿'
    await save(ctx, last.text)
  } else {
    await saveGuard(ctx, last)
  }
  const book = await readBook(ctx, expected, archived)
  const databaseHash = sha(await bytes(ctx.database))
  Object.assign(evidence, {
    databaseHash, revision: book.revision, receipts: book.receipts, versions: book.versions, historyHash: book.historyHash,
    sourceHash: sourceHash(book, book.chapters), archivedId: archived.id, orderedIds: book.chapters.map(c => c.id),
    chapterTextHashes: book.chapters.map(c => sha(c.text)),
  })
  if (pdfOnly) {
    await exportPdf(ctx, book, databaseHash)
    await ctx.closeWindow()
    await checkDatabase(ctx, databaseHash, 'pdf-only-closed')
    evidence.complete = true
    return
  }
  await conflict(ctx, book)
  await checkDatabase(ctx, databaseHash, 'after-conflict')
  if (scale) {
    await cancelLargeJob(ctx, book)
    await checkDatabase(ctx, databaseHash, 'after-cancel')
  }
  const manifest = { schema: 1, exercise, work: book.title, cases: [] }
  const cases = [
    ['current', 'current', options('末页', { includeWork: false, includeChapter: false })],
    ['range', 'range', options('连选', { separation: 'rule', indent: true, lineEnding: 'crlf', bom: true })],
    ['custom', 'custom', options('分章交付', { split: true })],
    ['whole-txt', 'whole', options('全书')],
    ['whole-markdown', 'whole', options('全书', { format: 'markdown' })],
    ['whole-docx', 'whole', options('全书', { format: 'docx', separation: 'page' })],
    ['whole-html', 'whole', options('全书', { format: 'html' })],
    ['whole-epub', 'whole', options('全书', { format: 'epub' })],
  ]
  for (const [name, scope, settings] of cases) {
    const result = await publish(ctx, book, name, scope, settings)
    manifest.cases.push(result)
    await checkDatabase(ctx, databaseHash, name)
    await ctx.pass(name + ': source SHA-256, preview names, published bytes, receipt and database checked')
  }
  await verifyOutputTree(ctx, manifest)
  const serialized = JSON.stringify(manifest, null, 2)
  evidence.manifestSha256 = sha(serialized)
  await writeFile(join(ctx.root, 'export-manifest.json'), serialized, { flag: 'wx' })
  await ctx.closeWindow()
  await checkDatabase(ctx, databaseHash, 'closed')
  await ctx.launch()
  await ctx.openProject()
  assert.equal(await ctx.draft().inputValue(), last.text)
  const reopened = await readBook(ctx, expected, archived)
  assert.deepEqual(reopened, book)
  await verifyPreferences(ctx)
  await checkDatabase(ctx, databaseHash, 'reopened')
  assert.deepEqual(ctx.evidence.errors, [])
  evidence.complete = true
  await writeFile(join(ctx.root, 'five-formats.json'), JSON.stringify({
    schema: 1, exercise, exeSha256: ctx.evidence.exeSha256, ...evidence,
  }, null, 2), { flag: 'wx' })
  await ctx.pass('All five formats retained. Restart preserves the database, draft, archive and version history; only formatting preferences persisted')
  // Preserve the completed five-format evidence even if the separate PDF
  // renderer fails. A targeted PDF retry always builds a new synthetic book.
  if (!scale) await exportPdf(ctx, book, databaseHash)
  await ctx.closeWindow()
  await checkDatabase(ctx, databaseHash, 'final-close')
}
