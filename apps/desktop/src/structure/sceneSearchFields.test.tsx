import { describe,it,expect } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import type { StoryNode } from './structureApi'
import { nodeSearchFields } from './sceneSearchFields'
import { SavedSceneFields } from './SavedSceneFields'

const node:StoryNode={id:'node',parentId:null,levelId:'scene',title:'同名场',summary:'摘要',notes:'备注',order:1,archived:false,
  revision:3,primaryVariantId:null,archiveRootId:null,attributes:{'视角/距离~近':'人物观察'},scene:{schema:'vss.scene.v1',goal:'🌊目标\r\n求救',
    conflict:'冲突',outcome:'结果',time:'倒叙时间',place:'地点',progress:72,
    clues:[{id:'first',text:'同文线索𠮷',targetId:null},{id:'second',text:'同文线索𠮷',targetId:'other'}]}}
describe('saved node scene search projection',()=>{
  it('maps only approved native text fields without normalizing author bytes or exposing IDs',()=>{
    const fields=nodeSearchFields(node,true)
    expect(fields['scene/goal']).toBe('🌊目标\r\n求救')
    expect(Object.keys(fields).filter(k=>k.startsWith('scene/'))).toEqual(['scene/goal','scene/conflict','scene/outcome','scene/time','scene/place','scene/clues/0/text','scene/clues/1/text'])
    expect(fields['attributes/视角~1距离~0近']).toBe('人物观察')
  })
  it('keeps each same-text clue in its canonical field while rendering its stable identity',()=>{
    const fields=nodeSearchFields(node,true)
    expect(fields['scene/clues/0/text']).toBe(fields['scene/clues/1/text'])
    const html=renderToStaticMarkup(<SavedSceneFields scene={node.scene!}/>)
    expect(html).toContain('data-clue-id="first"><p data-search-field="scene/clues/0/text"')
    expect(html).toContain('data-clue-id="second"><p data-search-field="scene/clues/1/text"')
    expect(html).toContain('已回收')
  })
  it('leaves old structure-only snapshots and absent scene data unsupported rather than inventing fields',()=>{
    expect(Object.keys(nodeSearchFields(node,false)).some(k=>k.startsWith('scene/'))).toBe(false)
    expect(Object.keys(nodeSearchFields({...node,scene:undefined},true)).some(k=>k.startsWith('scene/'))).toBe(false)
    expect(nodeSearchFields(node,false).description).toBe('备注')
  })
})
