import {useLayoutEffect, useRef, type ReactNode} from 'react'
import './documentUtilityDialog.css'

export function DocumentUtilityDialog({label, dirty, onClose, children}: {
  label: string
  dirty: boolean
  onClose: () => void
  children: ReactNode
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useLayoutEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])

  return <dialog className="document-utility-dialog" aria-label={label} ref={ref}
    onCancel={event => { event.preventDefault(); if (!dirty) onClose() }}
    onKeyDown={event => event.stopPropagation()}>
    {children}
  </dialog>
}
