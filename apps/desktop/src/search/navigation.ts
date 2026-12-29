/** Stable identities and freshly verified evidence; titles and offsets are never identities. */
export type SearchMode = 'literal'|'semantic'
export type SearchKind = 'mapMarker'|'assetVersion'|'boardCard'|'work'|'document'|'text'|'chapter'|'storyNode'|'storyEvent'|'character'|'loreEntity'|'world'|'timeline'|'settingRule'|'contentVariant'|'comment'
export interface NavigationContext {
  mapId?:string|null;layerId?:string|null;boardId?:string|null;assetId?:string|null;assetVersionId?:string|null
  workId?:string|null; documentId?:string|null; chapterId?:string|null; nodeId?:string|null
  /** Key scoped to the freshly verified screenplay revision. */
  screenplayKey?:string|null
  /** Display only. The item and key still identify the paragraph. */
  screenplayParagraph?:number|null
  variantId?:string|null; blockId?:string|null; worldId?:string|null
  documentRevision?:number|null; blockRevision?:number|null;usageId?:string|null;usageRevision?:number|null
}
export interface SearchNavigationTarget {
  projectId:string; kind:SearchKind; id:string; occurrence:string|null; context:NavigationContext
  revision:number; sha256:string; uri:string
  selection:{field:string;start:number;end:number;text:string}|null
}
export interface WorkRelationEvidence {id:string;revision:number;sourceWorkId:string;targetWorkId:string}
export interface SearchReference {
  id:string;relation:string;title:string;context:string;target:SearchNavigationTarget
  workRelation?:WorkRelationEvidence
}
/**
 * The host applies its normal save/IME barrier, then checks the target's identity
 * and expected revision before showing it. UTF-16 spans refer to the LF view of
 * selection.field, never to a concatenation of a work or an arbitrary DOM node.
 * `text` targets name a DocumentItem; variants also carry their occurrence ID.
 * A Character occurrence names its CharacterWorkLink and carries usageId /
 * usageRevision plus workId; a null occurrence names the shared character.
 * `sha256` hashes the native search projection (fields + context + evidence),
 * not just a body string. Call resolve/follow immediately before navigation;
 * do not compare this digest with the editor's manuscript hash.
 * `comment` quote spans refer to the stored quote; only a verified Text
 * reference supplies the corresponding body span. Host code must never infer
 * a paragraph or chapter from a matching title.
 */
export type SearchNavigator = (target:SearchNavigationTarget,confirm?:()=>Promise<SearchNavigationTarget>,
  intent?:'origin')=>void|Promise<void>

// The projection digest covers the record, not the selected span within it.
export function sameSearchHit(a: SearchNavigationTarget, b: SearchNavigationTarget) {
  return a.projectId === b.projectId && a.kind === b.kind && a.id === b.id &&
    a.occurrence === b.occurrence && a.revision === b.revision && a.sha256 === b.sha256 &&
    a.selection?.field === b.selection?.field && a.selection?.text === b.selection?.text &&
    a.selection?.start === b.selection?.start && a.selection?.end === b.selection?.end
}
