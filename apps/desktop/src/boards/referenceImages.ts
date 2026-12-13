import type { Board, BoardGraph, BoardImage, BoardReferenceImage } from './model'

interface GalleryImage {
  key:string
  cardId:string
  cardTitle:string
  cardNumber:number
  assetId:string
  versionId:string
  image?:BoardImage
  primary:boolean
  roles:BoardReferenceImage[]
}

export function referenceImages(board:Board,graph:BoardGraph):GalleryImage[] {
  const versions = new Map(graph.assets.map(image=>[image.versionId,image]))
  const links = new Map<string,BoardReferenceImage[]>()
  for (const link of graph.referenceImages ?? []) {
    const list=links.get(link.cardId)
    if (list) list.push(link)
    else links.set(link.cardId,[link])
  }
  return board.cards.flatMap((card,index)=>{
    const album = new Map<string,GalleryImage>()
    function get(assetId:string,versionId:string) {
      const key=[assetId,versionId].join(':')
      const saved=album.get(key)
      if (saved) return saved
      const version=versions.get(versionId)
      const entry:GalleryImage={key:card.id+':'+key,cardId:card.id,cardTitle:card.display.title,cardNumber:index+1,
        assetId,versionId,image:version?.assetId===assetId?version:undefined,primary:false,roles:[]}
      album.set(key,entry)
      return entry
    }
    if(card.assetId && card.versionId) get(card.assetId,card.versionId).primary=true
    for(const link of links.get(card.id) ?? []) get(link.assetId,link.versionId).roles.push(link)
    return [...album.values()]
  })
}
