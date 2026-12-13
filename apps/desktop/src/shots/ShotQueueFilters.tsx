import { statusLabels } from './model'
import { emptyFilters,hasFilters,queueIssues,sourceTypes,type QueueFilters } from './productionQueue'

export function ShotQueueFilters({filters,change,disabled,visible,total}:{
  filters:QueueFilters;change:(next:QueueFilters)=>void;disabled:boolean;visible:number;total:number
}) {
  return <fieldset className="sh-queue-filters" disabled={disabled}>
    <legend>制作筛选</legend>
    <label className="sh-queue-query">搜索镜头或来源<input type="search" value={filters.query}
      onChange={event=>change({...filters,query:event.target.value})}/></label>
    <label>制作状态<select aria-label="按制作状态筛选" value={filters.status}
      onChange={event=>change({...filters,status:event.target.value as QueueFilters['status']})}>
      <option value="">全部状态</option>
      {Object.entries(statusLabels).map(([key,label])=><option key={key} value={key}>{label}</option>)}</select></label>
    <label>镜头来源<select aria-label="按镜头来源筛选" value={filters.source}
      onChange={event=>change({...filters,source:event.target.value as QueueFilters['source']})}>
      <option value="">全部来源</option>
      {Object.entries(sourceTypes).map(([key,label])=><option key={key} value={key}>{label}</option>)}</select></label>
    <label>制作待办<select aria-label="按制作待办筛选" value={filters.issue}
      onChange={event=>change({...filters,issue:event.target.value as QueueFilters['issue']})}>
      <option value="">全部镜头</option><option value="any">有待办</option>
      {Object.entries(queueIssues).map(([key,label])=><option key={key} value={key}>{label}</option>)}</select></label>
    {hasFilters(filters) && <div className="sh-queue-filter-info"><output aria-label="筛选结果">{visible} / {total} 个镜头</output>
      <button type="button" onClick={()=>change(emptyFilters)}>清除筛选</button></div>}
  </fieldset>
}
