import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

// Run after pnpm build. Only this isolated, synthetic dist is served.
const dist = resolve(dirname(fileURLToPath(import.meta.url)), 'dist');
await readFile(resolve(dist, 'index.html'));
const executablePath = process.env.VSS_EDGE_PATH ?? 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe';
let origin;
let browser;
const checkpoints = [];
const pageErrors = [];
const externalRequests = [];
const pass = label => { checkpoints.push(label); console.log(`PASS ${checkpoints.length}: ${label}`); };
const server = createServer(async (req, res) => {
  try {
    if (req.headers.host !== new URL(origin).host) { res.writeHead(403).end(); return; }
    if (req.method !== 'GET' && req.method !== 'HEAD') { res.writeHead(405).end(); return; }
    const pathname = new URL(req.url, origin).pathname;
    const path = pathname === '/' ? '/index.html' : pathname;
    if (!/^\/(index\.html|assets\/[A-Za-z0-9_.-]+)$/.test(path)) { res.writeHead(404).end(); return; }
    const body = await readFile(resolve(dist, `.${path}`));
    res.setHeader('Content-Type', path.endsWith('.js') ? 'text/javascript' : path.endsWith('.css') ? 'text/css' : path.endsWith('.svg') ? 'image/svg+xml' : 'text/html; charset=utf-8');
    res.setHeader('Cache-Control', 'no-store');
    res.end(req.method === 'HEAD' ? undefined : body);
  } catch { res.writeHead(404).end(); }
});

try {
  await new Promise((resolve, reject) => { server.once('error', reject); server.listen(0, '127.0.0.1', resolve); });
  assert.equal(server.address().address, '127.0.0.1');
  origin = `http://127.0.0.1:${server.address().port}`;
  browser = await chromium.launch({ executablePath, headless: true });
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  await context.route('**/*', route => {
    if (new URL(route.request().url()).origin === origin) return route.continue();
    externalRequests.push(route.request().url());
    return route.abort();
  });
  const page = await context.newPage();
  page.on('pageerror', error => pageErrors.push(error.message));
  page.setDefaultTimeout(8000);
  const button = name => page.getByRole('button', { name, exact: true });
  const combo = name => page.getByRole('combobox', { name, exact: true });
  const draft = () => page.getByRole('textbox', { name: '正文草稿', exact: true });
  const expectDraft = async expected => assert.equal(await draft().inputValue(), expected);
  console.log(JSON.stringify({ browser: await browser.version(), node: process.version, platform: process.platform, arch: process.arch, executablePath, origin, synthetic: true }));
  await page.goto(origin);
  await draft().waitFor();
  const original = await draft().inputValue();
  const dirty = `${original}\n验收草稿：保留完整字节、标点与换行。📝\n第二行。`;
  await draft().fill(dirty);
  await expectDraft(dirty);
  pass('synthetic draft changed and exact text retained');

  const firstScene = page.getByRole('button', { name: '01 渡口的来信', exact: true });
  const secondScene = page.getByRole('button', { name: '02 旧放映室里没有寄出的第二封来信（上）', exact: true });
  await firstScene.focus();
  await page.keyboard.press('Tab');
  assert.equal(await secondScene.evaluate(el => document.activeElement === el), true);
  assert.equal(await firstScene.getAttribute('aria-pressed'), 'true');
  assert.equal(await secondScene.getAttribute('aria-pressed'), 'false');
  await expectDraft(dirty);
  await page.keyboard.press('Enter');
  assert.equal(await secondScene.getAttribute('aria-pressed'), 'true');
  assert.notEqual(await draft().inputValue(), dirty);
  await firstScene.focus();
  await page.keyboard.press('Enter');
  await expectDraft(dirty);
  pass('Tab moves outline focus without selecting or changing draft; Enter selects and original draft survives return');

  await button('预览布局').click();
  await page.getByRole('dialog', { name: '布局预览', exact: true }).waitFor();
  await button('取消并保留').click();
  assert.equal(await button('预览布局').evaluate(el => document.activeElement === el), true);
  await expectDraft(dirty);
  await button('预览布局').click();
  await button('确认移除并模拟失败').click();
  await expectDraft(dirty);
  assert.match(await page.getByRole('status').innerText(), /模拟应用失败/);
  assert.equal(await button('预览布局').evaluate(el => document.activeElement === el), true);
  pass('layout preview cancellation and simulated failure preserve dirty draft exactly');

  await button('全局工作空间').click();
  await button('项目工作空间').click();
  await button('正文').click();
  await expectDraft(dirty);
  await combo('主题').selectOption({ label: '深色' });
  await combo('密度').selectOption({ label: '紧凑' });
  await expectDraft(dirty);
  await combo('主题').selectOption({ label: '浅色' });
  await combo('密度').selectOption({ label: '舒适' });
  await expectDraft(dirty);
  pass('workspace switching and appearance settings preserve dirty draft exactly');

  await button('编辑系统模板').click();
  const templateDialog = page.getByRole('dialog', { name: '编辑系统模板', exact: true });
  await templateDialog.waitFor();
  assert.match(await templateDialog.innerText(), /系统原版“纸月三栏” · 工具栏在顶部/);
  await combo('工具栏位置').selectOption({ label: '底部' });
  await button('保存用户副本').click();
  assert.equal(await button('编辑系统模板').evaluate(el => document.activeElement === el), true);
  assert.equal(await page.getByText('系统原版 · 工具栏在顶部', { exact: true }).count(), 1);
  assert.equal(await page.getByText('纸月三栏 · 用户副本 1', { exact: true }).count(), 1);
  assert.equal(await page.getByText('来源：纸月三栏 · 工具栏在底部', { exact: true }).count(), 1);
  await button('编辑系统模板').click();
  assert.equal(await combo('工具栏位置').inputValue(), '顶部');
  await button('取消').click();
  await expectDraft(dirty);
  pass('system template remains original; sourced user copy has independent toolbar position');

  await draft().focus();
  await page.keyboard.press('Alt+Shift+f');
  await button('退出专注').waitFor();
  await expectDraft(dirty);
  await page.keyboard.press('Alt+Shift+f');
  await button('专注写作').waitFor();
  await page.waitForFunction(() => document.activeElement?.textContent === '专注写作');
  assert.equal(await button('专注写作').evaluate(el => document.activeElement === el), true);
  await button('角色').click();
  await page.keyboard.press('Alt+Shift+f');
  await button('退出专注').waitFor();
  await page.waitForFunction(() => document.activeElement?.textContent === '退出专注');
  assert.equal(await button('退出专注').evaluate(el => document.activeElement === el), true);
  await page.keyboard.press('Alt+Shift+f');
  await page.waitForFunction(() => document.activeElement?.textContent === '专注写作');
  assert.equal(await button('专注写作').evaluate(el => document.activeElement === el), true);
  await button('正文').click();
  pass('focus shortcut enters and returns to trigger; character view uses available focus fallback');

  await draft().focus();
  await draft().evaluate(el => el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true, data: '合成' })));
  await draft().evaluate(el => el.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'f', code: 'KeyF', altKey: true, shiftKey: true, isComposing: true })));
  assert.equal(await button('退出专注').count(), 0);
  await button('专注写作').click();
  assert.equal(await button('退出专注').count(), 0);
  await expectDraft(dirty);
  await draft().evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '合成' })));
  await draft().focus();
  await page.keyboard.press('Control+End');
  await page.keyboard.type('Z');
  const typed = await draft().inputValue();
  assert.equal(typed, `${dirty}Z`);
  await page.keyboard.press('Alt+Shift+f');
  await button('退出专注').waitFor();
  await page.keyboard.press('Alt+Shift+f');
  await expectDraft(typed);
  pass('synthetic composition blocks shortcut and command; ordinary typing and shortcut resume after compositionend');

  await button('打开模拟副屏').click();
  await combo('副屏角色').waitFor();
  assert.equal(await combo('副屏角色').inputValue(), '1');
  await combo('副屏角色').selectOption({ label: '沈禾' });
  await button('角色').click();
  const primaryEditor = page.getByRole('region', { name: '主编辑器', exact: true });
  assert.equal(await primaryEditor.getByRole('heading', { name: '沈禾', exact: true }).count(), 1);
  await page.getByRole('button', { name: /^陆\s*陆遥$/ }).click();
  assert.equal(await primaryEditor.getByRole('heading', { name: '陆遥', exact: true }).count(), 1);
  assert.equal(await combo('副屏角色').inputValue(), '0');
  await button('正文').click();
  await expectDraft(typed);
  await button('收回到单屏').click();
  await expectDraft(typed);
  await button('恢复副屏').click();
  assert.equal(await combo('副屏角色').inputValue(), '0');
  await expectDraft(typed);
  pass('independent secondary selection rehydrates after simulated collapse/restore and preserves draft');

  await page.setViewportSize({ width: 900, height: 1000 });
  await draft().scrollIntoViewIfNeeded();
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  assert.equal(await draft().isVisible(), true);
  await expectDraft(typed);
  await draft().focus();
  assert.equal(await draft().evaluate(el => document.activeElement === el), true);
  await page.setViewportSize({ width: 1440, height: 1000 });
  pass('900px browser viewport reflows without horizontal document overflow and editor remains reachable');

  assert.deepEqual(pageErrors, []);
  assert.deepEqual(externalRequests, []);
  pass('no browser page errors or external requests');
  if (process.env.VSS_WORKSPACE_SCREENSHOT) {
    assert.equal(resolve(process.env.VSS_WORKSPACE_SCREENSHOT), process.env.VSS_WORKSPACE_SCREENSHOT, 'screenshot path must be absolute');
    await page.screenshot({ path: process.env.VSS_WORKSPACE_SCREENSHOT, fullPage: true });
  }
  console.log(JSON.stringify({ result: 'passed', checkpoints, caveat: 'Isolated synthetic browser fixture only; no real projects, real Windows IME, native DPI, physical secondary monitor, or native crash acceptance.' }));
} finally {
  try { if (browser) await browser.close(); }
  finally { if (server.listening) await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve())); }
}
