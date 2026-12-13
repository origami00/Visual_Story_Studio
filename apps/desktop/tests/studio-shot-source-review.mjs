import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runStudio} from './studio-native.mjs'

await runStudio(async ({page,open,request,commands})=>{
  const button=name=>page.getByRole('button',{name,exact:true})
  const field=name=>page.getByLabel(name,{exact:true})
  const click=name=>button(name).click()
  const exact=text=>page.getByText(text,{exact:true})
  const dialog=page.getByRole('dialog',{name:'核对分镜来源',exact:true})
  const sourceImage=dialog.getByAltText('来源主图 · 合成海岸.png · v2')
  const choose=name=>dialog.getByRole('checkbox',{name,exact:true})
  async function native(command,args) {
    const reply=await request(command,args)
    assert.equal(reply.error,undefined,command)
    return reply.value
  }
  async function visual(name) {
    await click('视觉')
    await page.getByRole('menuitem',{name,exact:true}).click()
  }
  async function importImage(trigger) {
    await click(trigger)
    await click('导入文件')
    await page.locator('dialog.asset-dialog').waitFor({state:'detached'})
    return field('查看资产版本').inputValue()
  }
  async function saveBoard() {
    await click('保存故事板')
    await exact('已保存到项目').waitFor()
  }

  const projectId=(await native('list_projects',{}))[0].id
  const {id:workId,documentId}=(await native('list_works',{projectId}))[0]
  const range={projectId,workId}
  await visual('视觉资产')
  const first=await importImage('导入素材')
  const second=await importImage('导入新版本')
  assert.notEqual(first,second)
  await click('关闭视觉资产')

  await visual('故事板')
  await click('新建故事板')
  await field('板名').fill('合成排演板')
  await click('添加分镜')
  await field('卡片标题').fill('初版来源')
  await field('镜头说明').fill('初版动作。')
  await field('图片版本').selectOption(first)
  await saveBoard()
  await click('镜头管理')
  await click('从分镜建镜')
  await field('镜头名称').fill('独立镜头名')
  await field('画面内容').fill('原有制作画面。')
  await field('预计时长（秒）').fill('3.250')
  await field('制作状态').selectOption('planned')
  await field('台词').fill('合成台词。')
  await click('保存镜头')
  await button('选择镜头 · 独立镜头名').waitFor()
  await click('关闭镜头管理')

  await visual('故事板')
  await click('序列卡片 · 初版来源')
  await field('卡片标题').fill('修订的来源')
  await field('镜头说明').fill('修订构图。')
  await field('图片版本').selectOption(second)
  await saveBoard()
  await click('关闭视觉故事板')

  await visual('镜头管理')
  await click('核对分镜来源')
  await dialog.getByText('原有制作画面。',{exact:true}).waitFor()
  await dialog.getByText('修订构图。',{exact:true}).waitFor()
  await sourceImage.waitFor()
  assert.equal(await sourceImage.getAttribute('src'),
    'data:image/png;base64,'+readFileSync(new URL('./fixtures/shoreline-2.png',import.meta.url)).toString('base64'))
  assert.equal(await button('确认采用所选内容').isEnabled(),false)
  await choose('采用分镜画面').check()
  await choose('附加此版本为分镜原画').check()

  const firstSnapshot=await native('read_shot_list',range)
  const boards=await native('read_visual_boards',range)
  boards.boards[0].cards[0].display.description='并发分镜的最新构图。'
  await native('save_visual_board',{request:{...range,documentId,commandId:crypto.randomUUID(),
    expectedRevision:boards.revision,board:boards.boards[0]}})
  await click('确认采用所选内容')
  await dialog.getByRole('alert').waitFor()
  assert.deepEqual((await native('read_shot_list',range)).shots,firstSnapshot.shots)
  assert.equal(await button('确认采用所选内容').isEnabled(),false)
  await click('读取最新对照')
  await dialog.getByText('并发分镜的最新构图。',{exact:true}).waitFor()
  assert.equal(await choose('采用分镜画面').isChecked(),false)
  await choose('采用分镜画面').check()

  const other=await native('read_shot_list',range)
  other.shots[0].brief.dialogue='并发场记写入的台词。'
  const changed=await native('mutate_shot_list',{request:{...range,documentId,commandId:crypto.randomUUID(),
    expectedRevision:other.revision,action:{kind:'putShot',shot:other.shots[0]}}})
  await click('确认采用所选内容')
  await dialog.getByRole('alert').waitFor()
  assert.deepEqual((await native('read_shot_list',range)).shots,changed.shots)
  await click('读取最新对照')
  await dialog.getByText('并发分镜的最新构图。',{exact:true}).waitFor()
  await choose('采用分镜画面').check()
  await choose('附加此版本为分镜原画').check()
  await click('确认采用所选内容')
  await exact('已采用所选分镜内容').waitFor()
  assert.equal(await field('镜头名称').inputValue(),'独立镜头名')
  assert.equal(await field('画面内容').inputValue(),'并发分镜的最新构图。')
  assert.equal(await field('台词').inputValue(),'并发场记写入的台词。')
  assert.equal(await field('预计时长（秒）').inputValue(),'3.25')
  assert.equal(await field('制作状态').inputValue(),'planned')
  assert.equal(commands.filter(cmd=>cmd==='mutate_shot_list').length,4)

  await open()
  const recovered=await native('read_shot_list',range)
  assert.equal(recovered.revision,changed.revision+1)
  assert.deepEqual(recovered.shots[0].pins.map(pin=>[pin.versionId,pin.usageRole]),[[first,'画面参考'],[second,'分镜原画']])
  await visual('镜头管理')
  await click('核对分镜来源')
  await dialog.getByText('镜头已绑定此固定版本。',{exact:true}).waitFor()
  assert.equal(await choose('附加此版本为分镜原画').count(),0)
  assert.equal(await choose('采用分镜画面').count(),0)
}, {
  timeoutMs:30000,
  startupTimeoutMs:600000,
  expectedError:(command,code)=>command==='mutate_shot_list' &&
    ['REVISION_CONFLICT','SHOT_SOURCE_CHANGED'].includes(code),
})
