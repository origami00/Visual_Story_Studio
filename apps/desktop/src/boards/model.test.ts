import {describe,expect,it} from 'vitest'
import {copyBoard,newBoard,newCard,orderCards} from './model'

describe('storyboard composition',()=>{
  it('creates independent card/edge IDs for a conflict copy and preserves asset pins',()=>{
    const board=newBoard('work')
    const first=newCard(board,'shot')
    board.cards.push({...first,assetId:'image',versionId:'v1'})
    const second=newCard(board,'note')
    board.cards.push(second)
    board.connections.push({id:'edge',sourceId:first.id,targetId:second.id,label:'回看',connectionType:'reference'})
    const copy=copyBoard(board)
    expect(copy.id).not.toBe(board.id)
    expect(copy.cards[0].versionId).toBe('v1')
    expect(copy.connections[0]).toMatchObject({sourceId:copy.cards[0].id,targetId:copy.cards[1].id})
    expect(copy.connections[0].id).not.toBe('edge')
  })
  it('reorders the presentation without moving either card',()=>{
    const board=newBoard('work')
    board.cards.push(newCard(board,'note'))
    board.cards.push(newCard(board,'shot'))
    expect(orderCards(board,0,1).cards).toEqual([board.cards[1],board.cards[0]])
    expect(orderCards(board,0,-1)).toBe(board)
  })
})
