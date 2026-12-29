import type {Action} from '../UI'

// Public identities remain stable when a localized label or a menu position changes.
// UI configuration can point at these actions. It cannot name a native command.
export const catalog={
  'app.appearance':['外观主题','全局'],
  'app.help':['操作与快捷键','全局'],
  'app.commands':['搜索命令','全局'],
  'library.center':['本机项目中心','项目库'],
  'project.works':['作品管理','项目'],
  'project.import':['导入文稿','项目'],
  'project.backups':['项目备份与恢复','项目'],
  'project.relations':['作品关系','作品'],
  'project.search':['项目搜索与引用','作品'],
  'project.semantic':['跨作品与世界关系检索','作品'],
  'project.resumeSearch':['继续上次搜索','作品'],
  'project.returnFromSearch':['返回搜索前文档','作品'],
  'writing.find':['在正文中查找','作品'],
  'writing.goToLine':['转到行列','正文'],
  'writing.search':['跨章节查找与替换','作品'],
  'writing.proof':['文稿校对','正文'],
  'writing.annotation':['书签与批注','正文'],
  'writing.stats':['写作统计','作品'],
  'writing.focus':['专注写作','作品'],
  'writing.history':['版本历史','作品'],
  'writing.nameVersion':['创建命名版本','作品'],
  'writing.export':['导出作品','作品'],
  'writing.compareFile':['对照外部稿','作品'],
  'writing.prompt':['生成提示任务','正文'],
  'writing.promptHistory':['提示任务记录','正文'],
  'writing.extensions':['本章扩展','作品'],
  'writing.merge':['高级版本','作品'],
  'writing.variants':['正文变体','作品'],
  'writing.assembly':['跨版本组稿','作品'],
  'workspace.windows':['辅助窗口','作品'],
  'story.structure':['故事骨架','作品'],
  'story.cast':['人物档案与关系','作品'],
  'story.lore':['世界观与设定集','作品'],
  'story.events':['故事事件与因果网络','作品'],
  'story.arcs':['人物状态与弧光','作品'],
  'story.curves':['故事曲线与分析','作品'],
  'story.diagnostics':['结构与叙事诊断','作品'],
  'story.timelines':['多世界与时间线','作品'],
  'visual.assets':['视觉资产','作品'],
  'visual.boards':['故事板','作品'],
  'visual.shots':['镜头管理','作品'],
  'visual.maps':['图片地图','作品'],
  'visual.atlas':['地理图集','作品'],
} as const

export type CommandId=keyof typeof catalog
export const ids=Object.keys(catalog) as CommandId[]
export const isCommand=(value:unknown):value is CommandId=>typeof value==='string'&&Object.hasOwn(catalog,value)
export const limits={toolbar:5,menu:12}
export type List=keyof typeof limits
export type Settings={keys:Partial<Record<CommandId,string>>;toolbar:CommandId[];menu:CommandId[]}
export type Surface='项目库'|'项目'|'总览'|'正文'
export const defaults=():Settings=>({keys:{},toolbar:[],menu:['app.commands','writing.history','project.search','writing.stats','app.help']})

export function applies(id:CommandId,surface:Surface){
  const scope=catalog[id][1]
  if(scope==='全局')return true
  if(scope==='项目库'||scope==='正文')return scope===surface
  if(scope==='项目')return surface!=='项目库'
  return surface==='总览'||surface==='正文'
}

export function actionsFor(commands:Action[],surface:Surface){
  const active=new Map<CommandId,Action>()
  for(const a of commands){
    if(!a.command||!applies(a.command,surface))continue
    if(active.has(a.command))throw new Error('命令重复注册')
    active.set(a.command,a)
  }
  return active
}

// Only additional, exact combinations. Never remap a text editing key, close,
// save, IME, navigation or reload shortcut. AltGraph is not a command modifier.
type Input=Pick<KeyboardEvent,'ctrlKey'|'metaKey'|'shiftKey'|'altKey'|'isComposing'|'keyCode'|'code'|'key'|'getModifierState'>
const allowed=/^Ctrl (?:Shift (?:[0-9BGMU]|F(?:2|4|6|8|9|10))|Alt [0-9])$/
export function chord(e:Input){
  if(!e.ctrlKey||e.metaKey||e.altKey===e.shiftKey||e.isComposing||e.keyCode===229||
      e.key==='Dead'||e.key==='Process'||e.getModifierState('AltGraph'))return
  const code=/^(?:Digit[0-9]|Key[A-Z]|F[0-9]{1,2})$/.test(e.code)?e.code.replace(/^(Digit|Key)/,''):''
  const name=(e.shiftKey?'Ctrl Shift ':'Ctrl Alt ')+code
  return allowed.test(name)?name:undefined
}
export const display=(chord:string)=>chord.replaceAll(' ',' + ')
export const available=[...'1234567890BGMU','F2','F4','F6','F8','F9','F10'].map(k=>'Ctrl Shift '+k)
  .concat([...'1234567890'].map(k=>'Ctrl Alt '+k))
export function assign(settings:Settings,id:CommandId,value:string):Settings{
  if(value&&!allowed.test(value))throw new Error('请使用列表里的组合键，系统和编辑按键保持不变。')
  const conflict=value&&ids.find(other=>other!==id&&settings.keys[other]===value)
  if(conflict)throw new Error(display(value)+' 已绑定到「'+catalog[conflict][0]+'」。请先移除原绑定。')
  const keys={...settings.keys}
  if(value)keys[id]=value
  else delete keys[id]
  return {...settings,keys}
}
export function listChange(settings:Settings,list:List,id:CommandId,offset?:-1|1):Settings{
  const next=[...settings[list]]
  const index=next.indexOf(id)
  if(offset!==undefined){
    const target=index+offset
    if(index<0||target<0||target>=next.length)return settings
    next.splice(index,1)
    next.splice(target,0,id)
  }else if(index<0){
    if(next.length>=limits[list])throw new Error('最多可添加 '+limits[list]+' 项。请先移除一个命令。')
    next.push(id)
  }else next.splice(index,1)
  return {...settings,[list]:next}
}

export function bindingFor(e:KeyboardEvent,settings:Settings,actions:Map<CommandId,Action>){
  if(e.defaultPrevented||e.repeat)return
  const key=chord(e)
  if(!key)return
  const id=ids.find(id=>settings.keys[id]===key)
  if(!id)return
  const action=actions.get(id)
  return action?.disabled?undefined:action
}

export function withBindings(actions:Action[],settings:Settings){
  return actions.map(a=>{
    const extra=a.command&&settings.keys[a.command]
    return extra?{...a,key:a.key?a.key+' / '+extra:extra}:a
  })
}
