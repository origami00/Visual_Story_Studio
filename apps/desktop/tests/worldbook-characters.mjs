// Optional P1-01 ↔ P1-04 test. Run in apps/desktop with the directory containing the character sources.
import assert from 'node:assert/strict'
import { join, resolve } from 'node:path'
import { build } from 'vite'

// Use the real implementations, even before both modules land in the same checkout.
async function loadModule(entry) {
  const result = await build({
    configFile: false, envDir: false, publicDir: false, logLevel: 'warn',
    build: { write: false, minify: false, lib: { entry: resolve(entry), formats: ['es'], fileName: 'interop' } },
  })
  const { output } = Array.isArray(result) ? result[0] : result
  const [chunk] = output.filter(item => item.type === 'chunk')
  assert.equal(chunk.imports.length, 0)
  return import('data:text/javascript;base64,' + Buffer.from(chunk.code).toString('base64'))
}

const { worldbookCharacters, directory, locate } = await loadModule(join(process.argv[2] ?? 'src/characters', 'directory.ts'))
const { characterLoreReferences } = await loadModule('src/worldbook/characterLinks.ts')
const projectId = 'p'
const both = { projectId, revision: 3 }
const person = id => ({ ...both, id, name: '苏鹤', characterType: '船工', archived: false,
  aliases: [], description: '', profile: {} })
const cast = { projectId, snapshot: 'people-12', links: [], relations: [], references: [], works: [],
  changes: [], events: [], characters: [person('first'), person('second'), { ...person('old'), archived: true }] }
const targets = worldbookCharacters(cast)
assert.deepEqual(targets.map(p => p.id).sort(), ['first', 'second'])
const use = { projectId, loreEntityId: 'tower', targetType: 'character', targetId: 'second',
  usageRole: '居所', alias: '', contextNote: '在灯塔中长大' }
const book = {
  projectId, snapshot: 'lore-9', targets, worlds: [], rules: [], calendars: [], timelines: [],
  proposals: [], history: [], relations: [],
  entities: [{ ...both, id: 'tower', name: '白潮塔', entityType: '建筑', worldId: null,
    description: '', sources: [], attributes: [] }],
  usages: [{ ...use, id: 'home' }, { ...use, id: 'office', usageRole: '值守地点' }],
}
const references = characterLoreReferences(book)
const index = directory({ ...cast, references })
for (const referenceId of ['home', 'office']) {
  assert.deepEqual(locate(index, 'second', referenceId), {
    projectId, snapshot: cast.snapshot, referenceId, characterId: 'second', type: 'lore',
    targetId: 'tower', workId: null,
  })
  assert.throws(() => locate(index, 'first', referenceId))
}
assert.throws(() => characterLoreReferences({ ...book, projectId: 'other' }))
assert.throws(() => characterLoreReferences({ ...book, usages: [{ ...use, id: 'gone', targetId: 'old' }] }))
console.log('PASS P1-04 worldbookCharacters → P1-01 characterLoreReferences → P1-04 directory + locate')
console.log('PASS namesake isolation, two usage IDs, separate snapshots, archived and foreign targets rejected')
