import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { SceneBoard, type SceneBoardData } from './index'

const blank: SceneBoardData = {
  projectId: 'p', workId: 'w', templateId: 't', snapshot: '1',
  statuses: [], nodes: [], characters: [], events: [], documents: [], clues: [],
}
it('distinguishes an empty work from malformed source data without displaying foreign references', () => {
  const render = (data: SceneBoardData) => renderToStaticMarkup(createElement(SceneBoard, { data }))
  expect(render(blank)).toContain('还没有场景')
  const broken = render({ ...blank, characters: [{ id: 'a', workId: 'other', projectId: 'p', name: '外部秘密' }] })
  expect(broken).toContain('role="alert"')
  expect(broken).not.toContain('外部秘密')
  expect(broken).not.toContain('还没有场景')
})
