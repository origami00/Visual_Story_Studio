import { ProjectSearch } from './ProjectSearch'
import type { ProjectSearchProps } from './ProjectSearch'
export type SemanticSearchProps=Omit<ProjectSearchProps,'mode'>
/** Offline, explicit relationship paths with the same native navigation barrier. */
export function SemanticSearch(props:SemanticSearchProps){return <ProjectSearch {...props} mode="semantic"/>}
