// Test-only host. No IPC, project files, browser storage or real manuscript.
import { createElement, useState } from 'react'
import { createRoot } from 'react-dom/client'
import '../src/studio.css'
import { ScreenplayStudio, type SaveRequest, type ScriptHost, type ScriptSnapshot,
  type SaveReceipt, type ScriptGuard, type ScriptReferenceTarget, type ScriptReferences } from '../src/screenplay'

if (!import.meta.env.DEV || location.hostname !== '127.0.0.1' ||
    location.pathname !== '/tests/screenplay-fixture.html') {
  throw Error('The screenplay fixture requires its dedicated loopback test URL')
}

const identity = {
  kind: 'screenplay' as const, projectId: 'test-project', workId: 'test-work', documentId: 'test-script',
}
const characters = [{ id: 'test-lin', name: '林遥' }]
const speaker = { characterId: characters[0].id, characterNameSnapshot: characters[0].name }
let saved: ScriptSnapshot = {
  ...identity, revision: 1, title: '末班渡轮',
  lines: [
    { key: 'first', kind: 'scene_heading', text: '售票室', scene: { setting: 'interior', time: '凌晨' } },
    { key: 'rain', kind: 'action', text: '　雨敲着玻璃。\r\n值班员合上账本。  ' },
    { key: 'cue', kind: 'character_cue', text: '林遥', speech: speaker },
    { key: 'paper', kind: 'action', text: '她把船票按在窗口。' },
    { key: 'second', kind: 'scene_heading', text: '河湾站台', scene: { setting: 'exterior', number: '2A' } },
    { key: 'locked', kind: 'action', text: '渡轮从雾里露出一盏绿灯。', readOnly: true },
    { key: 'voice', kind: 'voice_over', text: '等灯灭了，就开船。', speech: { ...speaker, dialogueType: 'voice_over' } },
    { key: 'log', kind: 'action', text: Array.from({ length: 74 }, (_, i) =>
      '航次 ' + (i + 1) + '　𠮷野递来一张船票，背面画着 e\u0301 和一片 🪶。').join('\n') },
    { key: 'cut', kind: 'transition', text: '淡出' },
  ],
}
const attempts: SaveRequest[] = []
const commits = new Map<string, { request: SaveRequest; receipt: SaveReceipt }>()
let loseReceipt = true

function lookup(request: SaveRequest) {
  const existing = commits.get(request.commandId)
  if (existing && JSON.stringify(existing.request) !== JSON.stringify(request)) {
    throw Error('IDEMPOTENCY_KEY_REUSED')
  }
  return existing ? structuredClone(existing.receipt) : null
}

const host: ScriptHost = {
  async checkReceipt(request) { return lookup(request) },
  async save(request) {
    attempts.push(structuredClone(request))
    if (request.kind !== identity.kind || request.projectId !== identity.projectId ||
        request.workId !== identity.workId || request.documentId !== identity.documentId || !request.commandId) {
      throw Error('COMMAND_PERMISSION_DENIED')
    }
    const replay = lookup(request)
    if (replay) return replay
    if (request.expectedRevision !== saved.revision) throw Error('REVISION_CONFLICT')
    const receipt = { ...identity, commandId: request.commandId, revision: saved.revision + 1 }
    saved = { ...saved, revision: receipt.revision, lines: structuredClone(request.lines) }
    commits.set(request.commandId, { request: structuredClone(request), receipt })
    // Lose only the reply. A new command ID on retry must fail the revision check.
    if (loseReceipt) {
      loseReceipt = false
      throw Error('MIGRATION_COMMIT_UNKNOWN')
    }
    return structuredClone(receipt)
  },
}

const root = createRoot(document.getElementById('studio')!)
let generation = 0
let release: (() => void) | undefined
let gate: Promise<void> | undefined
let closeCount = 0
let fileCount = 0
let guard: ScriptGuard | undefined
let conflict = false
let route = saved
const inspected: ScriptReferenceTarget[] = []
function references(initial: ScriptSnapshot): ScriptReferences {
  return {
    projectId: initial.projectId, workId: initial.workId, documentId: initial.documentId,
    revision: initial.revision, levelId: 'scene',
    structure: {
      workId: initial.workId, revision: 6, documentId: 'novel', documentRevision: 23, templateId: 'outline',
      templates: [{ id: 'outline', levels: [{ id: 'scene' }] }],
      nodes: [{ id: 'node', title: '临开船前', revision: 9, archived: false, levelId: 'scene' }],
      links: ['交班', '旧版交班'].map((chapterTitle, i) => ({
        id: 'l-' + i, nodeId: 'node', documentId: 'novel', chapterId: 'c-' + i, variantId: 'v',
        chapterTitle, chapterArchived: i === 1,
      })),
    },
    placements: [{ headingKey: 'first', nodeId: 'node', documentNodeLinkId: 'script-first' }],
    inspect: target => { inspected.push(structuredClone(target)) },
  }
}
const delayed: ScriptHost = {
  async save(request) {
    if (gate) await gate
    return host.save(request)
  },
  async checkReceipt(request) {
    if (conflict) throw Error('REVISION_CONFLICT')
    return lookup(request)
  },
}
function GuardHarness({ initial, autoSaveMs }: { initial: ScriptSnapshot; autoSaveMs?: number }) {
  const [, report] = useState<ScriptGuard>()
  return <ScreenplayStudio initial={initial} host={delayed} characters={characters} autoSaveMs={autoSaveMs}
    files={{ write: async () => { fileCount++; return true } }}
    onGuardChange={next => { guard = next; report(next) }} onClose={() => closeCount++}/>
}
function guards(autoSaveMs?: number) {
  loseReceipt = false
  guard = undefined
  conflict = false
  route = structuredClone(saved)
  root.render(<GuardHarness key={++generation} initial={route} autoSaveMs={autoSaveMs}/>)
}
function changeProject() {
  root.render(<GuardHarness key={generation} initial={{ ...route, projectId: 'test-other-project' }}/>)
}
function longPassages() {
  const lines: ScriptSnapshot['lines'] = [
    { key: 'head', kind: 'scene_heading', text: '甲板' },
    { key: 'cjk', kind: 'action', text: '风声未停'.repeat(1000) },
    { key: 'latin', kind: 'action', text: 'Watch'.repeat(1000) },
    { key: 'cluster', kind: 'action', text: '𠮷野🪶e\u0301\r\n'.repeat(102) },
    ...Array.from({length: 196}, (_, i) => ({
      key: 'tail' + i, kind: 'action' as const, text: '第' + i + '条台本提示',
    })),
    { key: 'last', kind: 'scene_heading', text: '远岸' },
  ]
  root.render(<GuardHarness key={++generation} initial={{ ...saved, lines }}/>)
  return lines.slice(1, 4)
}
function reopen() {
  root.render(createElement(ScreenplayStudio, {
    key: ++generation, initial: structuredClone(saved), host, characters, references: references(saved),
    onClose: () => root.render(null),
  }))
}

Object.assign(window, {
  screenplayFixture: {
    reopen,
    guards, changeProject, longPassages,
    inspected: () => structuredClone(inspected),
    loseThenConflict: () => { loseReceipt = true; conflict = true },
    pause: () => { gate = new Promise<void>(done => { release = done }) },
    resume: () => { release?.(); gate = undefined },
    signals: () => structuredClone({ guard, closeCount, fileCount }),
    state: () => structuredClone({ saved, attempts, commits: commits.size }),
  },
})
reopen()
