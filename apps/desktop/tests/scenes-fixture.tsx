import { createRoot } from 'react-dom/client'
import { useRef, useState } from 'react'
import '../src/studio.css'
import { SceneBoard, fromStructure, type SceneBoardData, type SceneCommand, type SceneReference } from '../src/scenes'

const scope = { projectId: 'p', workId: 'w', templateId: 't' }
const person = { projectId: 'p', workId: 'w', id: '1', name: '叶秋' }
const scenes = [
  ['夜航', '旅客散去，码头只剩一盏灯。', '旧渡口', 100],
  ['遗失物', '值班室里放着一盒未寄出的录音带，标签上写着明天的日期。', '值班室', 65],
  ['来电', '电话铃响，对面的人叫出了她的小名。', '候船厅', 25],
  ['离港', '渡船缓缓靠岸。', '浮桥', 0],
] as const
const initial: SceneBoardData = {
  ...scope, snapshot: '1',
  characters: [person], events: [{ ...person, name: '错过末班船' }], documents: [{ ...person, name: '夜航初稿' }],
  statuses: [{ id: 'draft', name: '草稿' }, { id: 'ready', name: '已定稿' }],
  nodes: scenes.map(([title, summary, place, progress], i) => ({
    id: String(i), title, summary, place, progress, time: '夜 · 外', sortOrder: i,
    workId: 'w', templateId: 't', levelId: 'l', parentId: null, isScene: true, revision: 1,
    goal: i ? '' : '找到末班船的船长', conflict: '', outcome: '', status: i ? 'draft' : 'ready',
    characterIds: i === 0 ? ['1'] : [], eventIds: [], documentIds: [],
  })),
  clues: [{ id: 'first', workId: 'w', sourceId: '1', text: '录音带上的日期', targetId: null }],
}

function Fixture() {
  const [data, setData] = useState(initial)
  const [guard, setGuard] = useState(false)
  const [fail, setFail] = useState(false)
  const [calls, setCalls] = useState(0)
  const [hold, setHold] = useState(false)
  const [holdAck, setHoldAck] = useState(false)
  const [readOnly, setReadOnly] = useState(false)
  const release = useRef<() => void>(() => {})
  const [jumped, setJumped] = useState('')
  function refresh() {
    setData(prev => ({ ...prev, snapshot: String(Number(prev.snapshot) + 1) }))
  }
  function structure() {
    setData(fromStructure('p', {
      documentId: 'd', workId: 'w', revision: 8, documentRevision: 2, templateId: 't',
      templates: [{ id: 't', levels: [{ id: 'l', index: 1, allowChildren: false }] }],
      nodes: initial.nodes.map(n => ({ ...n, archived: false, order: n.sortOrder })),
      links: [false, true].map((chapterArchived, i) => ({
        id: 'link' + i, nodeId: '0', chapterId: 'ch' + i, chapterTitle: i ? '删除章' : '起航',
        chapterArchived, documentId: 'd',
      })),
    }, 'l'))
  }
  async function commit(c: SceneCommand) {
    setCalls(v => v + 1)
    if (c.snapshot !== data.snapshot || c.workId !== data.workId) throw new Error('快照已变化')
    if (fail) throw new Error('合成拒绝')
    const snapshot = String(Number(data.snapshot) + 1)
    if (c.kind === 'move') {
      const next = { ...data, snapshot, nodes: data.nodes.map(n =>
        ({ ...n, sortOrder: c.orderedIds.indexOf(n.id), revision: n.revision + 1 })) }
      if (hold) release.current = () => setData(next)
      else setData(next)
    } else if (c.kind === 'edit') {
      setData({ ...data, snapshot, nodes: data.nodes.map(n => n.id !== c.nodeId ? n :
        { ...n, ...c.fields, revision: n.revision + 1 }) })
    } else {
      const clues = c.kind === 'addClue'
        ? [...data.clues, { id: snapshot, workId: 'w', sourceId: c.nodeId, text: c.text, targetId: null }]
        : data.clues.map(clue => clue.id !== c.clueId ? clue :
          { ...clue, targetId: c.kind === 'resolveClue' ? c.targetId : null })
      setData({ ...data, snapshot, clues })
    }
    if (holdAck) await new Promise<void>(resolve => { release.current = resolve })
  }
  return <main className="studio">
    <div hidden>
      <button id="fail" onClick={() => setFail(!fail)}/>
      <button id="refresh" onClick={refresh}/>
      <button id="hold" onClick={() => setHold(!hold)}/>
      <button id="holdAck" onClick={() => setHoldAck(!holdAck)}/>
      <button id="release" onClick={() => release.current()}/>
      <button id="readOnly" onClick={() => setReadOnly(!readOnly)}/>
      <button id="structure" onClick={structure}/>
      <button id="switch" onClick={() => setData(prev => {
        const projectId = prev.projectId === 'p' ? 'other' : 'p'
        const update = (entry: SceneReference) => ({ ...entry, projectId })
        return { ...prev, projectId, characters: prev.characters.map(update),
          documents: prev.documents.map(update), events: prev.events.map(update) }
      })}/>
      <output id="model">{JSON.stringify({ data, calls, guard, jumped })}</output>
    </div>
    <SceneBoard data={data} onCommit={readOnly ? undefined : commit} onProtectedChange={setGuard}
      onJump={(kind, id) => setJumped(kind + '/' + id)} onChapter={link => setJumped(link.id)}/>
  </main>
}
createRoot(document.getElementById('root')!).render(<Fixture/>)
