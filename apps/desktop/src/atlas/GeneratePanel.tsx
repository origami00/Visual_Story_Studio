import { useRef, useState } from 'react'
import { Icon } from '../Icons'
import { mapFailure } from '../maps/api'
import { atlasNative,featureNames,featureTypeList,type AtlasData,type FeatureFields,type FeatureType,type Generation,type Recipe } from './api'

interface Props {
  data:AtlasData
  atlasId:string
  disabled:boolean
  saving:boolean
  onCandidates:(fields:FeatureFields[])=>void
  onConfirm:(recipe:Recipe,token:string)=>void
  onCancel:()=>void
}

export function GeneratePanel({data,atlasId,disabled,saving,onCandidates,onConfirm,onCancel}:Props) {
  const [recipe,setRecipe]=useState<Recipe>({seed:'',prefix:'',featureType:'island',count:3})
  const [preview,setPreview]=useState<Generation>()
  const [error,setError]=useState('')
  const [loading,setLoading]=useState(false)
  const running=useRef(false)
  const valid=!!recipe.seed.trim()&&!!recipe.prefix.trim()&&Number.isInteger(recipe.count)&&recipe.count>=1&&recipe.count<=9
  function update(next:Partial<Recipe>){
    setRecipe({...recipe,...next});setPreview(undefined);onCandidates([]);setError('')
  }
  async function generate(){
    if(running.current||disabled||!valid)return
    running.current=true
    setError('');setPreview(undefined);onCandidates([]);setLoading(true)
    try{
      const next=await atlasNative.preview({projectId:data.projectId,snapshot:data.snapshot,atlasId,recipe})
      if(!next.token||next.candidates.length!==recipe.count||next.candidates.some(item=>item.featureType!==recipe.featureType))
        throw Error('生成预览未能核对。')
      setPreview(next);onCandidates(next.candidates)
    }catch(cause){
      setError(mapFailure(cause))
    }finally{
      running.current=false;setLoading(false)
    }
  }
  return <div className="map-marker-form atlas-editor">
    <h2>种子生成</h2>
    <p>草案按图面比例生成。确认后才加入图册。</p>
    <label>种子<input aria-label="地图生成种子" maxLength={128} value={recipe.seed} readOnly={disabled||loading}
      onChange={e=>update({seed:e.target.value})}/></label>
    <label>名称前缀<input aria-label="生成对象名称前缀" maxLength={160} value={recipe.prefix} readOnly={disabled||loading}
      onChange={e=>update({prefix:e.target.value})}/></label>
    <label>生成类型<select aria-label="生成地理类型" value={recipe.featureType} disabled={disabled||loading}
      onChange={e=>update({featureType:e.target.value as FeatureType})}>
      {featureTypeList.map(kind=><option key={kind} value={kind}>{featureNames[kind]}</option>)}
    </select></label>
    <label>数量<input aria-label="生成数量" min="1" max="9" type="number" value={recipe.count} readOnly={disabled||loading}
      onChange={e=>update({count:Number(e.target.value)})}/></label>
    {error&&<p role="alert" className="map-error">{error}</p>}
    {preview&&<p role="status">已预览 {preview.candidates.length} 个未保存对象</p>}
    <div className="map-form-actions">
      <button type="button" onClick={onCancel} disabled={saving||loading}>取消生成</button>
      <button type="button" onClick={()=>void generate()} disabled={disabled||loading||!valid}>
        <Icon name="view" size={15}/>{loading?'正在生成…':'生成预览'}
      </button>
      <button type="button" className="map-primary" disabled={disabled||loading||!preview}
        onClick={()=>{if(preview)onConfirm(recipe,preview.token)}}>确认生成</button>
    </div>
  </div>
}
