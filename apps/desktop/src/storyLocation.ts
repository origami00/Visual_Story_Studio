/** Optional ID-based hints shared by search and narrative diagnostics. */
export interface StoryInitialLocation {kind:string;id:string;mapId?:string;layerId?:string;assetId?:string;assetVersionId?:string;boardId?:string;nodeId?:string;clueId?:string;eventId?:string;characterId?:string;seriesId?:string;archived?:boolean;documentId?:string}
export type StoryNavigationConfirm=()=>Promise<boolean>
