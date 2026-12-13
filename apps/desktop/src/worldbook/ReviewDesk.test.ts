import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { ReviewDesk, VersionDesk } from './ReviewDesk'
import type { LoreEntity, WorldbookData } from './types'

const fact: LoreEntity = {
  id: 'boat', name: '潮舟', entityType: '交通', projectId: 'p', worldId: null,
  description: '只能在朔日出航。', revision: 3, sources: ['卷二'], attributes: [],
}
const data: WorldbookData = {
  projectId: 'p', snapshot: 'v1', entities: [fact], worlds: [], calendars: [], timelines: [],
  targets: [], usages: [], rules: [], relations: [],
  history: [{ projectId: 'p', id: 'old', entityId: fact.id, revision: 2, reason: '初版',
    fields: { ...fact, description: '每月两次。' } }],
  proposals: [{ id: 'prop', projectId: 'p', entityId: fact.id, revision: 1, baseRevision: 3,
    stage: 'pending', fields: { ...fact, description: '改用潮水判断。' } }],
}

it('shows a comparison and no path to write from a read-only review', () => {
  const markup = renderToStaticMarkup(createElement(ReviewDesk, { data, disabled: false }))
  expect(markup).toContain('待确认')
  expect(markup).toContain('只能在朔日出航。')
  expect(markup).toContain('改用潮水判断。')
  expect(markup).not.toContain('确认设定')
})

it('shows the selected historical version against the live fact, never against pending text', () => {
  const markup = renderToStaticMarkup(createElement(VersionDesk, { data, entity: fact }))
  expect(markup).toContain('每月两次。')
  expect(markup).toContain('只能在朔日出航。')
  expect(markup).not.toContain('改用潮水判断。')
})
