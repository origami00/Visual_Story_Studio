import assert from 'node:assert/strict'
import {runStudio} from './studio-native.mjs'

// A real SQLite file holds an authenticated synthetic forward batch and its
// authorized inverse. Browser UI gets only the production history APIs.
await runStudio(async({page,open,commands})=>{
  const original='合成字稿。灯塔亮了。𠮷\n下文保留。'
  const changed=original.replace('灯塔亮了','合成字稿')
  const prose=page.locator('textarea.prose')
  const history=page.getByTestId('history-pane')
  const visit=async(name,text)=>{
    if(!await history.isVisible())await page.getByTestId('open-history').click()
    const row=page.getByTestId('history-row').filter({hasText:name})
    await row.click()
    await page.waitForFunction(text=>document.querySelector('[data-testid="history-preview"]')?.textContent===text,text)
    assert.equal(await row.count(),1)
  }
  assert.equal(await prose.inputValue(),original)
  await visit('Codex 批量修改',changed)
  await visit('Codex 批量撤销',original)
  assert.equal(await prose.inputValue(),original)
  const newer=original+'新写的一句。'
  await prose.fill(newer)
  await prose.press('Control+s')
  await page.getByText('已保存',{exact:true}).first().waitFor()
  await open()
  assert.equal(await prose.inputValue(),newer)
  await visit('Codex 批量修改',changed)
  await visit('Codex 批量撤销',original)
  assert.equal(await prose.inputValue(),newer)
  assert.equal(commands.filter(command=>command==='save_document').length,1)
  assert.equal(commands.filter(command=>command==='restore_version').length,0)
},{testName:'business_api::batch::tests::revert_tests::chapter_reversal_history',timeoutMs:22000,startupTimeoutMs:900000})
