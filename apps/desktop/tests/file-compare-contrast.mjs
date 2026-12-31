// Forced colors can paint a second background behind text even when the
// reported foreground and highlight colors look fine. Sample the real ink.
import assert from 'node:assert/strict'
import { runStudio } from './studio-native.mjs'
import { adoptionFixture } from './file-adoption-fixture.mjs'

async function luminance(target, center = false) {
  const png = (await target.screenshot({ animations: 'disabled' })).toString('base64')
  return target.evaluate(async (_, { png, center }) => {
    const bytes = Uint8Array.from(atob(png), c => c.charCodeAt(0))
    const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }))
    const { width, height } = image
    const context = new OffscreenCanvas(width, height).getContext('2d')
    context.drawImage(image, 0, 0)
    // Exclude the edges so a bright border around invisible text cannot pass.
    const x = center ? Math.floor(width / 4) : 0, y = center ? Math.floor(height / 3) : 0
    const pixels = context.getImageData(x, y, width - 2 * x, height - 2 * y).data
    const linear = c => c <= 10 ? c / 3294.6 : ((c / 255 + 0.055) / 1.055) ** 2.4
    const light = []
    for (let i = 0; i < pixels.length; i += 4) {
      light.push(0.05 + 0.2126 * linear(pixels[i]) + 0.7152 * linear(pixels[i + 1]) + 0.0722 * linear(pixels[i + 2]))
    }
    return light
  }, { png, center })
}

// A visible state change needs more than a few antialiased pixels.
function distinct(a, b) {
  return a.length !== b.length || a.filter((v, i) => Math.max(v, b[i]) >= 3 * Math.min(v, b[i])).length >= 12
}

const first = '雾灯闪了三下。夜色深了，旧钟又响了。\r\n'
const second = '钟楼里的灯熄灭了。\r\n风吹帘子，窗开了。\n'

await runStudio(async context => {
  const { page } = context
  const { dialog, button, marks, compare, pick, read, initial, count, isolated } =
    await adoptionFixture(context, first, second)
  const open = button('差异目录', dialog)
  const directory = page.getByRole('dialog', { name: '差异目录' })
  const search = directory.getByRole('searchbox', { name: '查找差异' })
  const row = directory.getByRole('button', { name: /^第 1 处，/u })
  const edit = page.getByRole('dialog', { name: '自行改写此处' })
  const review = page.getByRole('dialog', { name: '确认改写此处' })
  const failures = []
  // Compare the same control with the same label, without hover or focus.
  const snapshot = async (target, elsewhere) => {
    await elsewhere.focus()
    await page.mouse.move(0, 0)
    return luminance(target)
  }

  await compare()
  await pick(first.replace('旧钟', '铜铃') + second.replace('风吹', '风\t吹'))
  for (const colorScheme of ['dark', 'light']) {
    await page.emulateMedia({ forcedColors: 'active', colorScheme })
    assert.ok(await page.evaluate(() => matchMedia('(forced-colors: active)').matches))
    const check = async (name, mark) => {
      const light = (await luminance(mark, true)).sort((a, b) => a - b)
      const trim = Math.floor(light.length * 0.03)
      const ratio = light.at(-1 - trim) / light[trim]
      if (!(ratio >= 4.5)) failures.push(colorScheme + ' ' + name + ' ' + ratio.toFixed(2) + ':1')
    }
    const toggle = async (name, scope, elsewhere) => {
      const target = button(name, scope)
      const off = await snapshot(target, elsewhere)
      await target.click()
      assert.equal(await target.getAttribute('aria-pressed'), 'true')
      if (!distinct(off, await snapshot(target, elsewhere))) failures.push(colorScheme + ' ' + name)
    }
    await marks('旧钟', '铜铃')
    await check('原文', dialog.getByTestId('file-current-mark'))
    await check('外部稿', dialog.getByTestId('file-other-mark'))
    await toggle('字符编码', dialog, open)
    await button('字符编码', dialog).click()
    await open.click()
    await toggle('待核对', directory, search)
    await search.fill('#1')
    assert.equal(await row.getAttribute('aria-current'), 'true')
    const current = await snapshot(row, search)
    for (const name of ['已保存正文片段', '外部稿片段']) {
      await check(name, directory.getByRole('region', { name }).locator('mark'))
    }
    await search.press('Escape')

    await button('自行改写', dialog).click()
    await edit.getByRole('textbox', { name: '改写内容' }).fill('风铃')
    await button('预览改写', edit).click()
    for (const name of ['改写前正文', '改写后正文']) {
      await check(name, review.getByRole('region', { name }).locator('mark'))
    }
    await button('取消', review).click()
    await button('下一处', dialog).click()
    await marks('', '\t')
    await check('此处为空', dialog.getByTestId('file-current-mark'))
    await check('Tab', dialog.getByTestId('file-other-mark'))
    await open.click()
    await search.fill('#1')
    assert.notEqual(await row.getAttribute('aria-current'), 'true')
    if (!distinct(current, await snapshot(row, search))) failures.push(colorScheme + ' 目录当前行')
    await search.press('Enter')
  }
  assert.equal(count('save_document'), 0)
  assert.deepEqual(await read(), initial)
  await isolated(1)
  assert.deepEqual(failures, [])
  console.log('PASS forced light and dark colors distinguish selected controls, text, empty marks and tabs')
}, { timeoutMs: 20000 })
