import { expect, it, vi } from 'vitest'
import { leaves, validLayout, type Node, type View } from './layout'
import { LayoutStore, nameError, planTemplate, presets, templatesForProject, type Template } from './layoutTemplates'

const script: View = { id: 'script', kind: 'script' }
const first: View = { id: 'one', kind: 'preview' }
const second: View = { id: 'two', kind: 'preview' }
function pair(left: Node, right: Node, id = 'pair'): Node {
  return { id, axis: 'x', ratio: .5, first: left, second: right }
}

it('keeps the matching reference and asks to close only the other one, even in a narrow window', () => {
  const root = pair(script, pair(first, second, 'refs'))
  const plan = planTemplate(root, pair(second, script), { width: 400, height: 500 })
  expect(plan.removed).toEqual([first])
  expect(leaves(plan.next)).toEqual([second, script])
  expect(plan.hidden).toEqual([second])
  expect(validLayout(plan.next)).toBe(true)
})

it('keeps editor instances of the same kind, reserves exact matches and repairs colliding split IDs', () => {
  const root = pair(script, pair(first, second, 'refs'))
  const target = pair(pair({ kind: 'preview', id: 'slot' }, first, 'two'), script)
  const plan = planTemplate(root, target, { width: 1180, height: 680 })
  expect(leaves(plan.next)).toEqual([second, first, script])
  expect(plan.removed).toEqual([])
  expect(plan.added).toEqual([])
  expect(plan.hidden).toEqual([])
  expect(validLayout(plan.next)).toBe(true)
})

function memory() {
  const values = new Map<string, string>()
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => { values.set(key, value) },
    removeItem: (key: string) => { values.delete(key) },
  }
}

it('reopens a saved copy and the previous layout without overwriting the old settings', async () => {
  const storage = memory()
  const prior = pair(script, first)
  storage.setItem('vss.writer.areas.v1', JSON.stringify(prior))
  const store = new LayoutStore(() => storage)
  expect(store.initial.active).toEqual(prior)
  const templates = [{ name: '夜间校稿', layout: prior }]
  const next = { active: presets[0].layout, previous: prior, templates }
  await store.write(next)
  expect(new LayoutStore(() => storage).initial).toEqual(next)
  expect(storage.getItem('vss.writer.areas.v1')).toEqual(JSON.stringify(prior))
  for (const item of presets) expect(validLayout(item.layout)).toBe(true)
})

it('preserves unrecognized settings, refuses stale writers and never persists content fields', async () => {
  const key = 'vss.writer.areas.v2'
  const storage = memory()
  const firstWindow = new LayoutStore(() => storage)
  const stale = new LayoutStore(() => storage)
  const changed = { ...firstWindow.initial, active: script }
  await firstWindow.write(changed)
  const saved = storage.getItem(key)!
  await expect(stale.write(stale.initial)).rejects.toThrow(/其他窗口/)
  await expect(firstWindow.write({ ...changed, active: { ...script, text: '草稿' } as View })).rejects.toThrow()
  expect(storage.getItem(key)).toBe(saved)
  for (const bad of ['{', 'x'.repeat(400000), JSON.stringify({ ...JSON.parse(saved), layout_schema_version: 3 }),
    JSON.stringify({ ...JSON.parse(saved), layouts: { ...changed, previous: first } })]) {
    storage.setItem(key, bad)
    const reader = new LayoutStore(() => storage)
    expect(reader.initial.active).toEqual(presets[0].layout)
    expect(reader.warning).toBeTruthy()
    await expect(reader.write(changed)).rejects.toThrow()
    expect(storage.getItem(key)).toBe(bad)
  }
})

it('does not swap the reference panes when a generated ID also appears later in the template', () => {
  const desk = pair(script, { id: 'A', kind: 'tree' })
  const target = pair(script, pair({ id: 'A', kind: 'preview' }, { id: 'slot-1', kind: 'preview' }, 'r'))
  const frame = { width: 960, height: 720 }
  const applied = planTemplate(desk, target, frame)
  expect(planTemplate(applied.next, target, frame).next).toEqual(applied.next)
})

it('freezes the validated geometry before waiting for a storage lock', async () => {
  const storage = memory()
  const store = new LayoutStore(() => storage)
  const active = { ...script }
  vi.stubGlobal('navigator', { locks: { request: async (_key: string, run: () => Promise<void>) => {
    await Promise.resolve()
    return run()
  } } })
  try {
    const saving = store.write({ ...store.initial, active })
    Object.assign(active, { text: '草稿' })
    await saving
    expect(storage.getItem('vss.writer.areas.v2')).not.toContain('草稿')
    expect(new LayoutStore(() => storage).initial.active).toEqual(script)
  } finally { vi.unstubAllGlobals() }
})

const projectId = '00000001-0000-4000-8000-000000000000'
const target = {
  workId: '00000002-0000-4000-8000-000000000000',
  documentId: '00000003-0000-4000-8000-000000000000',
  chapterId: '00000004-0000-4000-8000-000000000000',
}

it('reopens project task templates with only exact window scopes and bounded placement', async () => {
  const storage = memory()
  const store = new LayoutStore(() => storage)
  const scoped: Template = {
    name: '剧情核对', layout: presets[1].layout,
    task: { projectId, slots: [{ role: 'reference', target,
      placement: { preferOther: true, x: 500, y: 500, width: 620, height: 640 } }] },
  }
  const empty: Template = { name: '单窗口写作', layout: script, task: { projectId, slots: [] } }
  const global: Template = { name: '单栏', layout: script }
  const layouts = { ...store.initial, templates: [scoped, empty, global] }
  await store.write(layouts)
  const key = 'vss.writer.areas.v2'
  const raw = storage.getItem(key)
  expect(JSON.parse(raw!).layout_schema_version).toBe(3)
  const loaded = new LayoutStore(() => storage).initial.templates
  expect(templatesForProject(loaded, projectId)).toEqual([scoped, empty, global])
  expect(templatesForProject(loaded, target.workId)).toEqual([global])
  for (const invalid of [
    { ...scoped.task, projectId: 'other' },
    { projectId, slots: [{ role: 'reference', target: { ...target, text: '正文' } }] },
    { projectId, slots: [{ role: 'reference', target, placement: { x: -10 } }] },
  ]) {
    await expect(store.write({
      ...layouts, templates: [{ ...scoped, task: invalid as Template['task'] }],
    })).rejects.toThrow()
    expect(storage.getItem(key)).toBe(raw)
  }
})

it('rolls back exact device layout bytes if scoped windows cannot be restored', async () => {
  const storage = memory()
  const key = 'vss.writer.areas.v2'
  const legacy = JSON.stringify(script)
  storage.setItem('vss.writer.areas.v1', legacy)
  const store = new LayoutStore(() => storage)
  const next = { ...store.initial, active: presets[1].layout }
  const restore = vi.fn(async () => { throw new Error('章节已归档') })
  await expect(store.write(next, restore)).rejects.toThrow('章节已归档')
  expect(storage.getItem(key)).toBeNull()
  expect(storage.getItem('vss.writer.areas.v1')).toBe(legacy)
  await store.write(store.initial)
  const previous = storage.getItem(key)
  await expect(store.write(next, restore)).rejects.toThrow('章节已归档')
  expect(storage.getItem(key)).toBe(previous)
  expect(restore).toHaveBeenCalledTimes(2)
  await store.write(next, async () => {})
  expect(new LayoutStore(() => storage).initial).toEqual(next)
})

it('preserves changes from legacy windows during first migration and rejects confusing names', async () => {
  const storage = memory()
  const store = new LayoutStore(() => storage)
  storage.setItem('vss.writer.areas.v1', JSON.stringify(script))
  await expect(store.write(store.initial)).rejects.toThrow(/其他窗口/)
  expect(storage.getItem('vss.writer.areas.v2')).toBeNull()
  for (const name of ['上次布局', ' 标准写作 ', 'a\u2028b', 'ＡＢＣ', '\u200b']) {
    expect(nameError(name, [{ name: 'abc', layout: script }])).toBeTruthy()
  }
})
