import { invoke } from '@tauri-apps/api/core'
import type { Availability } from '../assets/api'

export interface BoardView { x:number; y:number; zoom:number }
export interface BoardCard {
  id:string; x:number; y:number; width:number; height:number
  display:{ kind:'shot'|'note'; title:string; description:string }
  nodeId:string|null; assetId:string|null; versionId:string|null
}
export interface BoardEdge { id:string; sourceId:string; targetId:string; connectionType:string; label:string }
export interface Board {
  id:string; workId:string|null; boardType:'storyboard'|'moodboard'; title:string
  view:BoardView; cards:BoardCard[]; connections:BoardEdge[]
}
export interface BoardImage {
  assetId:string; versionId:string; title:string; sourceName:string; version:number; availability:Availability
}
export interface BoardReferenceImage {
  id:string; cardId:string; assetId:string; versionId:string; usageRole:string; linkedRevision:number; boardRevision:number
}
export interface BoardGraph {
  revision:number; boards:Board[]; nodes:{id:string;title:string}[]
  assets:BoardImage[]; referenceImages?:BoardReferenceImage[]
}
export interface BoardWorkspaceProps {
  projectId:string; workId:string; documentId:string; onClose:()=>void; onDirtyChange?:(dirty:boolean)=>void
  onOpenShots?:(boardId:string,cardId?:string)=>void
}
export interface SaveBoardRequest { projectId:string; workId:string; documentId:string; expectedRevision:number; commandId:string; board:Board }
export const readBoards = (projectId:string,workId:string,referenceBoardId?:string)=>
  invoke<BoardGraph>('read_visual_boards',{projectId,workId,referenceBoardId})
export const saveBoard = (request:SaveBoardRequest)=>invoke<BoardGraph>('save_visual_board',{request})

export const position = (n:number)=>Math.max(-100000,Math.min(100000,Math.round(n)))
export function newBoard(workId:string):Board {
  return {id:crypto.randomUUID(),workId,boardType:'storyboard',title:'未命名故事板',view:{x:30,y:28,zoom:100},cards:[],connections:[]}
}
export function newCard(board:Board,kind:BoardCard['display']['kind']):BoardCard {
  const index=board.cards.length
  return {id:crypto.randomUUID(),width:196,height:132,x:position(24+(index%3)*226),y:position(24+Math.floor(index/3)*160),
    nodeId:null,assetId:null,versionId:null,display:{kind,title:(kind==='shot'?'分镜 ':'笔记 ')+(index+1),description:''}}
}
export function updateCard(board:Board,id:string,patch:Partial<BoardCard>):Board {
  return {...board,cards:board.cards.map(c=>c.id===id?{...c,...patch}:c)}
}
export function copyBoard(board:Board):Board {
  const ids=new Map(board.cards.map(c=>[c.id,crypto.randomUUID()]))
  return {...board,id:crypto.randomUUID(),title:Array.from(board.title).slice(0,145).join('')+' · 副本',
    cards:board.cards.map(c=>({...c,id:ids.get(c.id)!})),connections:board.connections.map(e=>({...e,id:crypto.randomUUID(),
      sourceId:ids.get(e.sourceId)!,targetId:ids.get(e.targetId)!}))}
}
export function orderCards(board:Board,from:number,to:number):Board {
  if(from===to || from<0 || to<0 || from>=board.cards.length || to>=board.cards.length)return board
  const cards=[...board.cards]
  cards.splice(to,0,cards.splice(from,1)[0])
  return {...board,cards}
}
