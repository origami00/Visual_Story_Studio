import { expect, it } from 'vitest'
import { arrange, attributeMap, matchRows, type TreeItem } from './tree'

function node(id:string,parentId:string|null,order:number,archived = false): TreeItem {
  return {id,parentId,order,archived,levelId:parentId ? 'scene' : 'act',title:'同名',summary:'',notes:id}
}

it('orders siblings independently, preserves duplicate names, and keeps their original records intact', () => {
  const input = [node('late','left',2),node('right',null,1),node('early','left',0),node('left',null,0)]
  const {rows,byParent} = arrange(input)
  expect(rows.map(r => [r.node.id,r.depth])).toEqual([['left',0],['early',1],['late',1],['right',0]])
  expect(byParent.get('left')?.map(n => n.id)).toEqual(['early','late'])
  expect(input[0].id).toBe('late')
})

it('finds matching descendants through collapsed branches and handles archives and chapter reverse lookup independently', () => {
  const {rows} = arrange([node('a',null,0),node('b','a',0),node('c','a',1,true),node('d',null,1)])
  const folded = new Set(['a'])
  expect(matchRows(rows,'','',false,null,folded).map(r => r.node.id)).toEqual(['a','d'])
  expect(matchRows(rows,'B','scene',false,new Set(['b','c']),folded).map(r => r.node.id)).toEqual(['b'])
  expect(matchRows(rows,'','',true,new Set(['c']),folded).map(r => r.node.id)).toEqual(['c'])
  expect(matchRows(rows,'','',false,new Set(),folded)).toEqual([])
})

it('flattens deep user-defined structures iteratively', () => {
  const input = Array.from({length:3000},(_,i) => node(String(i),i ? String(i-1) : null,0))
  expect(arrange(input).rows.at(-1)?.depth).toBe(2999)
})

it('rejects ambiguous attribute keys and preserves special keys as plain own properties', () => {
  expect(() => attributeMap([{key:'模式',value:'一'},{key:' 模式 ',value:'二'}])).toThrow('重复')
  expect(() => attributeMap([{key:'',value:'内容'}])).toThrow('名称')
  const values = attributeMap([{key:'__proto__',value:'保留'},{key:'',value:''}])
  expect(Object.keys(values)).toEqual(['__proto__'])
  expect(values['__proto__']).toBe('保留')
})
