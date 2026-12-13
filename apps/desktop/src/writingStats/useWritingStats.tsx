import {deferredDialog} from '../deferredDialog'
import { useLayoutEffect, useState } from 'react'
import type { Writer } from '../useWriter'
import type { ActivityReader } from './activity'

const WritingStatsDialog = deferredDialog('写作统计', () => import('./WritingStatsDialog').then(m => m.WritingStatsDialog))

/**
 * Mount once in the writing host, including while the dialog is closed.
 * A chapter change keeps the work session. Switching work or leaving the
 * project retires it. Only identifiers and the starting revision are retained.
 */
export function useWritingStats(writer: Writer, onGuard: (pending:boolean)=>void, readActivity?: ActivityReader) {
  const { project, work, chapter } = writer
  const scope = project && work ? JSON.stringify([project.id, work.id, work.documentId]) : ''
  const [session, bind] = useState<{scope:string; revision:number}>()
  const [opened, show] = useState('')
  const current = session?.scope === scope && work && session.revision <= work.revision
  useLayoutEffect(() => {
    if (!scope || !work) bind(undefined)
    else if (!current) bind({scope,revision:work.revision})
    if (opened !== scope || !chapter) show('')
  },[scope,current,work?.revision,opened,chapter?.id])

  function open() {
    if (!scope || !chapter || writer.busy || writer.blockedExit || document.querySelector('dialog[open]')) return
    if (writer.composing.current) {
      writer.fail('请先完成输入法组词，再查看写作统计。')
      return
    }
    show(scope)
  }

  const dialog = scope && scope === opened && project && work && chapter ?
    <WritingStatsDialog key={scope} projectId={project.id} work={work} chapterId={chapter.id}
      sessionStartRevision={current ? session.revision : null} readActivity={readActivity}
      saving={writer.saving.status} onGuard={onGuard} onClose={()=>show('')}/> : null
  return { open, dialog, visible:!!dialog }
}
