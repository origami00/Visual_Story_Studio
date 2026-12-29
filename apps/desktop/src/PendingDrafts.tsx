import { CreativeRecoveryDialog } from './CreativeRecoveryDialog'
import { RecoveryDialog } from './RecoveryDialog'
import type { Project } from './native'
import type { Writer } from './useWriter'

export function PendingDrafts({ project, writer, onClose }: {
  project: Project
  writer: Pick<Writer, 'busy' | 'error' | 'resolveDraft' | 'resolveCreative'>
  onClose: () => void
}) {
  if (project.drafts?.length) return <RecoveryDialog project={project} busy={!!writer.busy}
    error={writer.error} onResolve={writer.resolveDraft} onLater={onClose}/>
  const draft = project.creativeDrafts?.[0]
  return draft && <CreativeRecoveryDialog key={draft.id + draft.hash} draft={draft} projectId={project.id}
    busy={!!writer.busy} error={writer.error} resolve={writer.resolveCreative} later={onClose}/>
}
