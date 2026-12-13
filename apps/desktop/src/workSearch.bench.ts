import assert from 'node:assert/strict'
import { test } from 'vitest'
import type { Work } from './native'
import { createWorkSearch, createWorkSearchSession, searchWorkPage } from './workSearch'

// The active prose document from the standard or extended large-project
// fixture. Other works are outside the selected document's search scope.
function fixture(chapters: number): Work {
  return {
    id: 'synthetic-work', documentId: 'synthetic-document', title: '合成项目',
    revision: 2, sectioned: true, updatedAt: 1,
    chapters: Array.from({length: chapters}, (_, index) => ({
      id: `chapter-${index}`, title: `合成章 ${index + 1}`, archived: false, updatedAt: 1,
      text: `合成检索标记 ${chapters}/${index} ` + (index === 0
        ? '山川映雪🌊'.repeat(20_000) + '史'
        : '山下看潮声，纸上记星河。\r\n'.repeat(135)),
    })),
  }
}

for (const chapters of [36, 80]) {
  const snapshot = createWorkSearch(fixture(chapters), '合成检索标记')
  const counted = createWorkSearchSession(snapshot)
  const options = {offset: chapters === 36 ? 30 : 60, limit: 30}
  counted.count()
  test(`revisit a late page in ${chapters} chapters`, async ({bench}) => {
    assert.deepEqual(counted.page(options), searchWorkPage(snapshot, options))
    const result = await bench.compare(
      bench('rescan from the first chapter', () => { searchWorkPage(snapshot, options) }),
      bench('seek to the counted chapter', () => { counted.page(options) }),
    )
    process.stdout.write(JSON.stringify({
      chapters, offset: options.offset,
      scanMs: result.get('rescan from the first chapter').latency.p50,
      seekMs: result.get('seek to the counted chapter').latency.p50,
    }) + '\n')
  }, 15_000)
}
