import { useLayoutEffect, useRef } from 'react'
import { ProjectSearch, type ProjectSearchProps } from './ProjectSearch'
import { useSearchComposition } from './useSearchComposition'

export function StudioSearchDialog(props: ProjectSearchProps) {
  const ref = useRef<HTMLDialogElement>(null)
  const ime = useSearchComposition()
  useLayoutEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  return <dialog ref={ref} className="studio-search-dialog" {...ime.capture}
    aria-label={props.mode === 'semantic' ? '跨作品与世界关系检索' : '项目搜索与引用'}
    onCancel={event => {
      event.preventDefault()
      if (!ime.active(event.nativeEvent)) props.onClose()
    }}>
    <ProjectSearch {...props}/>
  </dialog>
}
