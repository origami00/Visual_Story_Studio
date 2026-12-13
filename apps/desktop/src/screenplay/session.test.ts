import { expect, it, vi } from 'vitest'
import type { Element, Elements } from './model'
import {
  ScriptSession, ScriptSessionError,
  type SaveReceipt, type SaveRequest, type ScriptSnapshot, type ScriptHost,
} from './session'

const action = (text: string, key = 'a'): Element => ({ key, kind: 'action', text })
const initial: ScriptSnapshot = {
  kind: 'screenplay', projectId: 'p', workId: 'w', documentId: 'd',
  title: '归航', revision: 7, lines: [action('潮起。')],
}
function receipt({ kind, projectId, workId, documentId, commandId, expectedRevision }: SaveRequest): SaveReceipt {
  return { kind, projectId, workId, documentId, commandId, revision: expectedRevision + 1 }
}
function open(snapshot = initial, check = true) {
  let counter = 0
  const save = vi.fn(async (request: SaveRequest) => receipt(request))
  const checkReceipt = vi.fn(async (request: SaveRequest): Promise<SaveReceipt | null> => receipt(request))
  const newKey = vi.fn(() => 'command-' + ++counter)
  const session = new ScriptSession(snapshot, check ? { save, checkReceipt } : { save }, newKey, [{ id: 'c', name: '云' }])
  return { session, save, checkReceipt, newKey }
}

it('rejects a novel or invalid projection before any host call', () => {
  for (const bad of [
    { kind: 'novel' }, { revision: 0.5 }, { projectId: ' ' }, { documentId: '' }, { workId: undefined },
    { lines: [] }, { lines: [action('一'), action('二')] }, { lines: [null] },
    { lines: [{ ...action(''), kind: 'unsupported' }] }, { lines: [action('\ud801')] },
    { lines: [{ ...action(''), scene: {} }] }, { lines: [{ ...action(''), speech: {} }] },
    { lines: [{ ...action(''), kind: 'scene_heading', scene: { setting: 'constructor' } }] },
    { lines: [{ ...action(''), kind: 'dialogue', speech: { dialogueType: '__proto__' } }] },
    { lines: [{ ...action(''), extra: '未知字段' }] },
  ]) expect(() => open({ ...initial, ...bad } as ScriptSnapshot)).toThrow(ScriptSessionError)
})

it('captures the exact submission, protects the baseline and rejects overlapping saves', async () => {
  const snapshot = structuredClone(initial)
  const { session, save, newKey } = open(snapshot)
  snapshot.documentId = 'different'
  await session.save(snapshot.lines)
  expect(newKey).not.toHaveBeenCalled()
  let release!: () => void
  save.mockImplementationOnce(request => new Promise(resolve => { release = () => resolve(receipt(request)) }))
  const draft = [action('潮退。\r\n🌙')]
  const first = session.save(draft)
  draft[0].text = '接着写'
  expect(session.busy).toBe(true)
  await expect(session.save(draft)).rejects.toMatchObject({ code: 'BUSY' })
  expect(save).toHaveBeenCalledExactlyOnceWith({
    kind: 'screenplay', projectId: 'p', workId: 'w', documentId: 'd',
    expectedRevision: 7, commandId: 'command-1', lines: [action('潮退。\r\n🌙')],
  })
  release()
  await first
  expect(session.revision).toBe(8)
  expect(session.busy).toBe(false)
  expect(session.isDirty(draft)).toBe(true)
  expect(session.isDirty([action('潮退。\r\n🌙')])).toBe(false)
})

it('replays an uncertain identical draft with its original ID even if the host mutated its copy', async () => {
  const { session, save, newKey, checkReceipt } = open()
  const draft = [action('回港。')]
  save.mockImplementationOnce(async request => {
    request.lines[0].text = '错误的适配器副作用'
    throw new Error('MIGRATION_COMMIT_UNKNOWN')
  }).mockRejectedValueOnce('PROJECT_BUSY')
  await expect(session.save(draft)).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
  await expect(session.save(draft)).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
  expect(session.pending).toBe(true)
  expect(session.isDirty(initial.lines)).toBe(true)
  await session.save(draft)
  expect(save.mock.calls[2][0]).toMatchObject({ commandId: 'command-1', lines: draft, expectedRevision: 7 })
  expect(newKey).toHaveBeenCalledTimes(1)
  expect(checkReceipt).not.toHaveBeenCalled()
  expect(session.pending).toBe(false)
  expect(session.revision).toBe(8)
})

it('checks an old command read-only before saving a changed draft at the confirmed revision', async () => {
  const { session, save, checkReceipt } = open()
  save.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN')
  await expect(session.save([action('过渡')])).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
  checkReceipt.mockRejectedValueOnce('PROJECT_BUSY')
  await expect(session.save([action('新稿')])).rejects.toMatchObject({ code: 'RECEIPT_UNAVAILABLE' })
  expect(save).toHaveBeenCalledTimes(1)
  await session.save([action('新稿')])
  expect(checkReceipt).toHaveBeenLastCalledWith(save.mock.calls[0][0])
  expect(save.mock.calls[1][0]).toMatchObject({ expectedRevision: 8, commandId: 'command-2', lines: [action('新稿')] })
  expect(session.revision).toBe(9)
})

it('never writes an undone draft to resolve an unknown result', async () => {
  for (const available of [false, true]) {
    const { session, save, checkReceipt } = open(initial, available)
    save.mockRejectedValueOnce(new Error('transport'))
    await expect(session.save([action('撤销')])).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
    checkReceipt.mockResolvedValueOnce(null)
    if (available) await session.save(initial.lines)
    else await expect(session.save(initial.lines)).rejects.toMatchObject({ code: 'RECEIPT_UNAVAILABLE' })
    expect(session.isDirty(initial.lines)).toBe(!available)
    expect(save).toHaveBeenCalledTimes(1)
    expect(session.revision).toBe(7)
  }
})

it('rejects mismatched receipts without advancing or issuing a new command', async () => {
  for (const bad of [
    { kind: 'novel' }, { commandId: 'other' }, { projectId: 'other' }, { workId: 'other' },
    { documentId: 'other' }, { revision: 7 }, { revision: 9 }, { revision: 8.5 },
  ]) {
    const { session, save, checkReceipt } = open()
    const wrong = async (request: SaveRequest) => ({ ...receipt(request), ...bad }) as SaveReceipt
    save.mockImplementationOnce(wrong)
    checkReceipt.mockImplementationOnce(wrong)
    await expect(session.save([action('甲')])).rejects.toMatchObject({ code: 'INVALID_RECEIPT' })
    await expect(session.save([action('乙')])).rejects.toMatchObject({ code: 'INVALID_RECEIPT' })
    expect(save).toHaveBeenCalledTimes(1)
    expect(session.pending).toBe(true)
    expect(session.revision).toBe(7)
  }
})

it('blocks conflicts, permission failures and local command collisions before a second write', async () => {
  for (const code of ['REVISION_CONFLICT', 'IDEMPOTENCY_KEY_REUSED']) {
    const { session, save } = open()
    save.mockRejectedValueOnce(new Error(code))
    await expect(session.save([action('一')])).rejects.toMatchObject({ code })
    await expect(session.save([action('二')])).rejects.toMatchObject({ code })
    expect(save).toHaveBeenCalledTimes(1)
  }
  const { session, save, newKey } = open()
  save.mockRejectedValueOnce('COMMAND_PERMISSION_DENIED')
  await expect(session.save([action('未授权')])).rejects.toMatchObject({ code: 'COMMAND_PERMISSION_DENIED' })
  expect(session.pending).toBe(false)
  newKey.mockReturnValueOnce('command-1')
  await expect(session.save([action('另一稿')])).rejects.toMatchObject({ code: 'IDEMPOTENCY_KEY_REUSED' })
  expect(save).toHaveBeenCalledTimes(1)
})

it('preserves a missing cast snapshot and guards read-only placement, binding and provenance', async () => {
  const reference: Element = {
    key: 'r', kind: 'dialogue', text: '别回头。', readOnly: true, sourceKeys: ['original'],
    speech: { characterId: 'removed', characterNameSnapshot: '云' },
  }
  const { session, save } = open({ ...initial, lines: [action('一'), reference, action('二', 'b')] })
  const shifted = [action('二', 'b'), reference, action('一')]
  for (const bad of [shifted, [action('一')], [{ ...reference, readOnly: false }], [{ ...reference, text: '改写' }]]) {
    await expect(session.save(bad)).rejects.toMatchObject({ code: 'READ_ONLY' })
  }
  const unbound = { ...reference, key: 'new', readOnly: false, sourceKeys: undefined }
  await expect(session.save([reference, unbound])).rejects.toMatchObject({ code: 'INVALID_CHARACTER' })
  for (const source of ['r', 'original']) {
    const copy = { ...action('冒名', 'copy'), sourceKeys: [source] }
    await expect(session.save([reference, copy])).rejects.toMatchObject({ code: 'INVALID_SOURCE' })
  }
  const crossed = { ...action('跨越', 'crossed'), sourceKeys: ['a'] }
  await expect(session.save([reference, crossed])).rejects.toMatchObject({ code: 'READ_ONLY' })
  expect(save).not.toHaveBeenCalled()
  await session.save([reference, { ...unbound, speech: { characterId: 'c', characterNameSnapshot: '云' } }])
  expect(save.mock.calls[0][0].lines[0]).toEqual(reference)
})

it('retains accepted split keys through undo and rejects forged or rewritten sources', async () => {
  const { session, save } = open()
  const split: Elements = ['甲', '乙'].map(key => ({ ...action(key, key), sourceKeys: ['a'] }))
  await session.save(split)
  await session.save(initial.lines)
  expect(session.isKnownSource('乙')).toBe(true)
  await session.save(split)
  for (const sourceKeys of [['其他'], ['甲'], ['a', 'a'], ['乙']]) {
    await expect(session.save([{ ...split[0], sourceKeys }])).rejects.toMatchObject({ code: 'INVALID_SOURCE' })
  }
  await expect(session.save([{ ...action('', 'x'), sourceKeys: ['fake'] }])).rejects.toMatchObject({ code: 'INVALID_SOURCE' })
  expect(save).toHaveBeenCalledTimes(3)
})

function derived(key: string, ...sourceKeys: string[]): Element {
  return { ...action(key, key), sourceKeys }
}

it('checks the missing receipt before committing children of a possibly persisted parent', async () => {
  for (const committed of [false, true]) for (const sources of [[], ['a']]) {
    const { session, save, checkReceipt } = open()
    save.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN')
    await expect(session.save([derived('x', ...sources)])).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
    expect(session.isKnownSource('x')).toBe(true)
    const draft = [derived('y', 'x'), derived('z', 'x')]
    checkReceipt.mockRejectedValueOnce('PROJECT_BUSY')
    await expect(session.save(draft)).rejects.toMatchObject({ code: 'RECEIPT_UNAVAILABLE' })
    expect(session.pending).toBe(true)
    expect(save).toHaveBeenCalledTimes(1)
    if (!committed) checkReceipt.mockResolvedValueOnce(null)
    await session.save(draft)
    const expected = committed ? ['x'] : sources
    expect(save.mock.calls[1][0]).toMatchObject({
      expectedRevision: committed ? 8 : 7, commandId: 'command-2',
      lines: [derived('y', ...expected), derived('z', ...expected)],
    })
    expect(session.isKnownSource('x')).toBe(committed)
    expect(session.isDirty(draft)).toBe(false)
    expect(session.isDirty(save.mock.calls[1][0].lines)).toBe(false)
    await session.save(draft)
    expect(save).toHaveBeenCalledTimes(2)
  }
})

it('resolves a rejected in-flight split without changing the editor frames or retry payload', async () => {
  for (const parent of [action('新增', 'x'), derived('x', 'a')]) {
    const { session, save, checkReceipt } = open()
    save.mockRejectedValueOnce('PROJECT_BUSY')
    const first = session.save([parent])
    expect(session.isKnownSource('x')).toBe(true)
    const split = [derived('y', 'x'), derived('z', 'x')]
    await expect(first).rejects.toMatchObject({ code: 'SAVE_FAILED' })
    expect(session.isKnownSource('x')).toBe(false)
    save.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN')
    await expect(session.save(split)).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
    expect(session.isDirty(split)).toBe(true)
    await session.save(split)
    expect(checkReceipt).not.toHaveBeenCalled()
    expect(save.mock.calls[2][0]).toEqual(save.mock.calls[1][0])
    expect(save.mock.calls[2][0].lines.map(line => line.sourceKeys)).toEqual([
      parent.sourceKeys ?? [], parent.sourceKeys ?? [],
    ])
    expect(split).toEqual([derived('y', 'x'), derived('z', 'x')])
    expect(session.isDirty(split)).toBe(false)
    expect(session.isDirty([derived('y', 'x'), { ...split[1], text: '改写' }])).toBe(true)
  }
})

it('retains earlier undo projections but uses a later committed parent for fresh splits', async () => {
  const { session, save } = open()
  const parent = [derived('x', 'a')]
  const previous = [derived('y', 'x'), derived('z', 'x')]
  save.mockRejectedValueOnce('PROJECT_BUSY')
  await expect(session.save(parent)).rejects.toMatchObject({ code: 'SAVE_FAILED' })
  await expect(session.save([derived('x')])).rejects.toMatchObject({ code: 'INVALID_SOURCE' })
  await session.save(previous)
  await session.save(parent)
  expect(session.isKnownSource('x')).toBe(true)
  await session.save(previous)
  expect(save.mock.calls[3][0].lines).toEqual([derived('y', 'a'), derived('z', 'a')])
  expect(session.isDirty(previous)).toBe(false)
  await session.save([derived('fresh', 'x')])
  expect(save.mock.calls[4][0].lines).toEqual([derived('fresh', 'x')])
})

it('deduplicates merged ancestors in source order through multiple confirmed non-commits', async () => {
  const { session, save, checkReceipt } = open({ ...initial, lines: [action('甲'), action('乙', 'b')] })
  save.mockRejectedValueOnce('PROJECT_BUSY').mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN')
  await expect(session.save([derived('x', 'b', 'a'), derived('t', 'a')])).rejects.toMatchObject({ code: 'SAVE_FAILED' })
  await expect(session.save([derived('y', 'x', 't', 'b')])).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
  expect(save.mock.calls[1][0].lines).toEqual([derived('y', 'b', 'a')])
  checkReceipt.mockResolvedValueOnce(null)
  await session.save([derived('z', 'y')])
  expect(save.mock.calls[2][0].lines).toEqual([derived('z', 'b', 'a')])
})

it('does not treat a refused retry as evidence of an earlier non-commit', async () => {
  const { session, save } = open()
  save.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN').mockRejectedValueOnce('PROJECT_BUSY')
  for (let i = 0; i < 2; i++) {
    await expect(session.save([derived('x', 'a')])).rejects.toMatchObject({ code: 'COMMIT_UNKNOWN' })
  }
  await session.save([derived('child', 'x')])
  expect(save.mock.calls[2][0]).toMatchObject({ lines: [derived('child', 'x')], expectedRevision: 8 })
})

it('rejects unknown, unauthorized and cross-reference keys even alongside an absent parent', async () => {
  const reference = { ...action('引用', 'r'), readOnly: true }
  const { session, save } = open({ ...initial, lines: [action('甲'), reference] })
  save.mockRejectedValueOnce('PROJECT_BUSY')
  await expect(session.save([action('新增', 'x'), reference])).rejects.toMatchObject({ code: 'SAVE_FAILED' })
  for (const key of ['fake', 'r']) {
    await expect(session.save([derived('y', 'x', key), reference])).rejects.toMatchObject({ code: 'INVALID_SOURCE' })
  }
  await expect(session.save([reference, derived('y', 'x')])).rejects.toMatchObject({ code: 'READ_ONLY' })
  expect(save).toHaveBeenCalledTimes(1)
})

it('preserves in-flight presentation sources while native recovery staging is pending',async()=>{
 let finish!:()=>void
 const gate=new Promise<void>(done=>finish=done)
 const initial:ScriptSnapshot={kind:'screenplay',projectId:'p',workId:'w',documentId:'d',revision:1,title:'合成',lines:[{key:'a',kind:'action',text:'原稿'}]}
 const host:ScriptHost={async stageDraft(){await gate},async save(request){return {kind:request.kind,projectId:request.projectId,workId:request.workId,documentId:request.documentId,commandId:request.commandId,revision:request.expectedRevision+1}}}
 let nonce=0;const session=new ScriptSession(initial,host,()=>`key-${++nonce}`,[])
 const pending=session.save([{key:'x',kind:'action',text:'新段'}]);expect(session.isKnownSource('x')).toBe(true)
 finish();await pending;expect(session.revision).toBe(2)
})

it('keeps a native rejected binding editable without an unresolved save', async () => {
  const {session,save}=open()
  const linked: Element = {
    key:'a',kind:'character_cue',text:'云',
    speech:{characterId:'c',characterNameSnapshot:'云'},
  }
  save.mockRejectedValueOnce('INVALID_CHARACTER')
  await expect(session.save([linked])).rejects.toMatchObject({code:'INVALID_CHARACTER'})
  expect(session.pending).toBe(false)
  await session.save([{...linked,speech:{characterNameSnapshot:'云'}}])
  expect(session.revision).toBe(8)
})

it('checks an uncertain receipt before accepting an archived roster change', async () => {
  const {session,save,checkReceipt}=open()
  const linked: Element = {
    key:'a',kind:'character_cue',text:'云',
    speech:{characterId:'c',characterNameSnapshot:'云'},
  }
  save.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN')
  await expect(session.save([linked])).rejects.toMatchObject({code:'COMMIT_UNKNOWN'})
  session.setCharacters([])
  await session.save([linked])
  expect(checkReceipt).toHaveBeenCalledExactlyOnceWith(save.mock.calls[0][0])
  expect(save).toHaveBeenCalledTimes(1)
  expect(session.pending).toBe(false)
  expect(session.revision).toBe(8)
  await session.save([{...linked,text:'台本化名'}])
  expect(session.revision).toBe(9)
})
