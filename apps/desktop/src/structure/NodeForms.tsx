import { useState } from 'react'
import type { Work } from '../native'
import { StructureForm } from './StructureForm'
import type { Action, Level, StoryNode, StructureView, Template } from './structureApi'
import { attributeMap } from './tree'

export interface FormActions { commit: (action: Action) => Promise<void>; close: () => void }

export function NodeForm({ node, parentId, level, commit, close }: FormActions & {
  node?: StoryNode; parentId: string|null; level: Level
}) {
  const [title, setTitle] = useState(node?.title ?? '')
  const [summary, setSummary] = useState(node?.summary ?? '')
  const [notes, setNotes] = useState(node?.notes ?? '')
  const [attrs, setAttrs] = useState(() => Object.entries(node?.attributes ?? {}).map(([key,value]) => ({key,value})))
  return <StructureForm title={node ? '编辑节点' : '新建' + level.name + '节点'} submit="保存节点" onDismiss={close}
    onSubmit={() => {
      if (!title.trim()) throw new Error('请填写节点名称。')
      const data = {title,summary,notes,attributes:attributeMap(attrs)}
      return commit(node ? {kind:'update',nodeId:node.id,data} : {kind:'create',parentId,levelId:level.id,data})
    }}>
    <label>节点名称<input required value={title} onChange={e => setTitle(e.target.value)}/></label>
    <label>摘要<textarea value={summary} onChange={e => setSummary(e.target.value)}/></label>
    <label>备注<textarea value={notes} onChange={e => setNotes(e.target.value)}/></label>
    <h4>自定义属性</h4>
    {attrs.map((attr,i) => <div className="structure-kv" key={i}>
      <input aria-label={'属性名 ' + (i+1)} value={attr.key}
        onChange={e => setAttrs(attrs.map((a,n) => n === i ? {...a,key:e.target.value} : a))}/>
      <input aria-label={'属性值 ' + (i+1)} value={attr.value}
        onChange={e => setAttrs(attrs.map((a,n) => n === i ? {...a,value:e.target.value} : a))}/>
      <button type="button" aria-label={'移除属性 ' + (i+1)} onClick={() => setAttrs(attrs.filter((_,n) => n !== i))}>移除</button>
    </div>)}
    <button type="button" onClick={() => setAttrs([...attrs,{key:'',value:''}])}>添加属性</button>
  </StructureForm>
}

const presets = [
  {name:'长篇小说',levels:'卷\n章\n节'},
  {name:'影视剧本',levels:'幕\n场'},
  {name:'自定义',levels:''},
]
export function TemplateForm({ view, commit, close }: FormActions & {view: StructureView}) {
  const [choice, setChoice] = useState(view.templates[0]?.id ?? 'new')
  const [preset, setPreset] = useState('长篇小说')
  const [name, setName] = useState('长篇小说')
  const [description, setDescription] = useState('')
  const [levels, setLevels] = useState(presets[0].levels)
  const existing = view.templates.find(t => t.id === choice)
  return <StructureForm title="选择层级模板" submit={existing ? '使用模板' : '创建并使用模板'} onDismiss={close}
    onSubmit={() => {
      if (existing) return commit({kind:'selectTemplate',templateId:existing.id})
      const names = levels.split(/\r?\n/).map(s => s.trim()).filter(Boolean)
      if (!name.trim() || !names.length) throw new Error('请输入模板名称和至少一个层级。')
      if (new Set(names).size !== names.length) throw new Error('同一模板内的层级名称须唯一。')
      return commit({kind:'createTemplate',name,description,levels:names})
    }}>
    <label>项目模板<select value={choice} onChange={e => setChoice(e.target.value)}>
      {view.templates.map(t => <option key={t.id} value={t.id}>{t.name} · v{t.version}</option>)}
      <option value="new">创建新模板</option></select></label>
    {existing ? <p>{existing.levels.map(l => l.name).join(' › ')}</p> : <>
      <label>起始模板<select value={preset} onChange={e => {
        const next = presets.find(p => p.name === e.target.value)!
        setPreset(next.name); setName(next.name === '自定义' ? '' : next.name); setLevels(next.levels)
      }}>{presets.map(p => <option key={p.name}>{p.name}</option>)}</select></label>
      <label>模板名称<input required value={name} onChange={e => setName(e.target.value)}/></label>
      <label>模板说明<textarea value={description} onChange={e => setDescription(e.target.value)}/></label>
      <label>层级名称（从上至下，每行一级）<textarea required value={levels} onChange={e => setLevels(e.target.value)}/></label>
    </>}
    <p>创建节点后，此作品将固定使用所选模板版本。</p>
  </StructureForm>
}

export function PlacementForm({ node, template, nodes, copy, commit, close }: FormActions & {
  node: StoryNode; template: Template; nodes:StoryNode[]; copy:boolean
}) {
  const level = template.levels.find(l => l.id === node.levelId)!
  const parents = new Set(template.levels.filter(l => l.index === level.index - 1 && l.allowChildren).map(l => l.id))
  const [parent, setParent] = useState(node.parentId ?? '')
  const siblings = nodes.filter(n => !n.archived && n.parentId === (parent || null) && (copy || n.id !== node.id))
    .sort((a,b) => a.order - b.order)
  const [index, setIndex] = useState(copy ? siblings.length : Math.min(node.order,siblings.length))
  return <StructureForm title={copy ? '复制节点' : '移动节点'} submit={copy ? '复制到此处' : '移动到此处'} onDismiss={close}
    onSubmit={() => commit({kind:copy ? 'copy' : 'move',nodeId:node.id,parentId:parent || null,index})}>
    <p>{node.title}</p>
    {copy && <p>复制活动子树及属性。新节点的正文关联为空。</p>}
    <label>目标父节点<select value={parent} onChange={e => { setParent(e.target.value); setIndex(0) }}>
      {level.index === 1 && <option value="">作品根层级</option>}
      {nodes.filter(n => !n.archived && parents.has(n.levelId)).map(n =>
        <option key={n.id} value={n.id}>{n.title} · {n.id.slice(-6)}</option>)}
    </select></label>
    <label>插入位置<select value={index} onChange={e => setIndex(Number(e.target.value))}>
      {siblings.map((n,i) => <option key={n.id} value={i}>{i+1} · 在「{n.title}」之前</option>)}
      <option value={siblings.length}>{siblings.length + 1} · 末尾</option>
    </select></label>
  </StructureForm>
}

export function LinkForm({ node, work, currentId, view, commit, close }: FormActions & {
  node: StoryNode; work: Work; currentId: string; view: StructureView
}) {
  const linked = new Set(view.links.filter(link => link.nodeId === node.id && link.documentId === work.documentId).map(l => l.chapterId))
  const chapters = work.chapters.filter(ch => !ch.archived && !linked.has(ch.id))
  const [chapter, setChapter] = useState(chapters.find(ch => ch.id === currentId)?.id ?? chapters[0]?.id ?? '')
  const [create, setCreate] = useState(false)
  const choices = view.linkVariants?.filter(item=>item.nodeId===node.id) ?? []
  const [selectedVariant, setVariant] = useState(choices.find(item=>item.primary)?.id ?? '')
  return <StructureForm title="关联正文" submit="保存关联" onDismiss={close} onSubmit={() => {
    if (!chapter) throw new Error('本作品没有可新增关联的活动章节。')
    if (!selectedVariant && !(create && !node.primaryVariantId)) throw new Error('请选择已有正文版本，或确认创建主正文版本。')
    return commit({kind:'link',nodeId:node.id,documentId:work.documentId,chapterId:chapter,
      expectedDocumentRevision:view.documentRevision,variantId:selectedVariant || null,createVariant:!selectedVariant && create})
  }}>
    <label>作品内章节<select value={chapter} required onChange={e => setChapter(e.target.value)}>
      {!chapters.length && <option value="">没有可关联章节</option>}
      {chapters.map(ch => <option key={ch.id} value={ch.id}>{work.chapters.indexOf(ch)+1} · {ch.title}</option>)}
    </select></label>
    {choices.length>0 && <label>正文版本<select value={selectedVariant} onChange={e=>setVariant(e.target.value)}>
      <option value="">请选择正文版本</option>{choices.map(item=><option key={item.id} value={item.id}>
        {item.name}{item.primary?'（主版本）':''}</option>)}
    </select></label>}
    {choices.length===0 && node.primaryVariantId && <p>请先在正文变体中准备可关联的小说版本。</p>}
    {!node.primaryVariantId && !selectedVariant && <label className="structure-check"><input type="checkbox" checked={create} required
      onChange={e => setCreate(e.target.checked)}/>为此节点创建主正文版本</label>}
  </StructureForm>
}
