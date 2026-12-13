import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import { ProjectSearch, SemanticSearch } from '../src/search'
import type { SearchNavigationTarget } from '../src/search'
import type { SearchApi, SearchScope } from '../src/search/native'
declare global {interface Window {searchCall:(command:string,args:unknown)=>Promise<any>;searchScope:SearchScope;searchSemantic:boolean}}
const call=window.searchCall
const api:SearchApi={catalog:scope=>call('catalog',scope),search:request=>call('search',request),page:(projectId,snapshotId,offset)=>call('page',{projectId,snapshotId,offset}),resolve:(projectId,snapshotId,hitId)=>call('resolve',{projectId,snapshotId,hitId}),follow:(projectId,snapshotId,hitId,referenceId)=>call('follow',{projectId,snapshotId,hitId,referenceId}),origin:(projectId,snapshotId)=>call('origin',{projectId,snapshotId}),cancel:(projectId,requestId)=>call('cancel',{projectId,requestId}),release:(projectId,snapshotId)=>call('release',{projectId,snapshotId})}
function Fixture(){const Component=window.searchSemantic?SemanticSearch:ProjectSearch;const [visible,setVisible]=useState(true);const [target,setTarget]=useState<SearchNavigationTarget|null>(null);return <>{visible?<Component {...window.searchScope} api={api} onClose={()=>setVisible(false)} onNavigate={target=>setTarget(target)}/>:<p>搜索已关闭</p>}<pre id="navigation" style={{whiteSpace:'pre-wrap',overflowWrap:'anywhere'}}>{JSON.stringify(target)}</pre></>}
createRoot(document.getElementById('root')!).render(<Fixture/> )
