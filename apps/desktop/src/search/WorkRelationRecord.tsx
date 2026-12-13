import type { WorkRelationEvidence } from './navigation'

export function WorkRelationRecord({evidence,works=[]}:{
  evidence:WorkRelationEvidence
  works?:{id:string;title:string}[]
}){
  const name=(id:string)=>works.find(work=>work.id===id)?.title??id
  return <details className="search-work-relation">
    <summary>查看作品关系记录</summary>
    <dl>
      <dt>原记录方向</dt><dd>{name(evidence.sourceWorkId)} → {name(evidence.targetWorkId)}</dd>
      <dt>来源作品 ID</dt><dd>{evidence.sourceWorkId}</dd>
      <dt>目标作品 ID</dt><dd>{evidence.targetWorkId}</dd>
      <dt>关系 ID</dt><dd>{evidence.id}</dd>
      <dt>关系版本</dt><dd>{evidence.revision}</dd>
    </dl>
  </details>
}
