import { describe, expect, it } from 'vitest'
import { draftStatus, scenes } from './story'

describe('会话草稿', () => {
  it('按场景比较原文，复原后清除该场景的未保存标记', () => {
    const drafts = scenes.map(scene => scene.text)
    drafts[0] += '回声'
    expect(draftStatus(0, drafts)).toBe('未保存')
    expect(draftStatus(1, drafts)).toBe('原始文本')
    drafts[0] = scenes[0].text
    expect(draftStatus(0, drafts)).toBe('原始文本')
  })
})
