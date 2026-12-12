import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { Worldbook, type WorldbookData } from './index'

const data: WorldbookData = {
  projectId: 'p', snapshot: 'one', worlds: [], calendars: [], timelines: [], targets: [], history: [],
  rules: [], relations: [], usages: [], proposals: [], entities: [],
}
const fact = {
  id: 'site', projectId: 'p', revision: 1, name: '北站', entityType: '地点',
  description: '海边的车站', attributes: [], worldId: null, sources: [],
}
const render = (data: WorldbookData) => renderToStaticMarkup(createElement(Worldbook, { data }))

it('shows only canonical facts in the library and counts proposals separately', () => {
  const view = render({ ...data, entities: [fact], proposals: [{
    id: 'p1', projectId: 'p', revision: 1, stage: 'pending', entityId: null, baseRevision: null,
    fields: { ...fact, name: '还未确认的南站' },
  }] })
  expect(view).toContain('北站')
  expect(view).not.toContain('还未确认的南站')
  expect(view).toContain('提案中心')
  expect(view).toContain('只读')
})
it('fails closed on malformed or cross-project records without exposing their text', () => {
  const view = render({ ...data, entities: [{ ...fact, projectId: 'other', name: '外部隐私' }] })
  expect(view).toContain('role="alert"')
  expect(view).not.toContain('外部隐私')
  expect(render(data)).toContain('暂无正式设定')
})
