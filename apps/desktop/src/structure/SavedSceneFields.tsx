import { Fragment } from 'react'
import type { SceneDetails } from './structureApi'
import { sceneSearchLabels } from './sceneSearchFields'

/** Read the same saved native facts as the scene editor, without drafting or copying them. */
export function SavedSceneFields({scene}:{scene:SceneDetails}){
  return <section aria-label="已保存场景信息">
    <h4>已保存场景信息</h4><small>可通过“打开场景卡”编辑，保存后重新搜索核对。</small>
    {sceneSearchLabels.map(([key,label])=><Fragment key={key}>
      <h4>{label}</h4><p data-search-field={'scene/'+key}>{scene[key]||'—'}</p>
    </Fragment>)}
    {!!scene.clues.length&&<><h4>已保存线索</h4><ol>{scene.clues.map((clue,index)=><li key={clue.id} data-clue-id={clue.id}>
      <p data-search-field={`scene/clues/${index}/text`}>{clue.text}</p>
      <small>{clue.targetId===null?'未回收':'已回收'}</small>
    </li>)}</ol></>}
  </section>
}
