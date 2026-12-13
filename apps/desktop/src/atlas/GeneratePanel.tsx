import {useEffect, useRef, useState} from 'react'
import {Icon} from '../Icons'
import {mapFailure} from '../maps/api'
import {atlasNative,featureNames,featureTypeList,type AtlasData,type FeatureFields,type FeatureType,type Generation,type Recipe} from './api'

interface Props {
  data:AtlasData
  atlasId:string
  disabled:boolean
  saving:boolean
  onCandidates:(fields:FeatureFields[])=>void
  onConfirm:(recipe:Recipe,token:string)=>void
  onCancel:()=>void
}
type TerrainParameters = {sourceFeatureId:string;edge:string;peak:string;sea:string;lapse:string}
type Plan = {snapshot:string;recipe:Recipe;result:Generation}

function finite(value:string,min:number,max:number) {
  const result=Number(value)
  return value.trim()!==''&&Number.isFinite(result)&&result>=min&&result<=max
}

export function GeneratePanel({data,atlasId,disabled,saving,onCandidates,onConfirm,onCancel}:Props) {
  const [mode,setMode]=useState<'seed'|'contour'>('seed')
  const [recipe,setRecipe]=useState<Recipe>({seed:'',prefix:'',featureType:'island',count:3})
  const [terrain,setTerrain]=useState<TerrainParameters>({sourceFeatureId:'',edge:'',peak:'',sea:'',lapse:''})
  const [preview,setPreview]=useState<Plan>()
  const [error,setError]=useState('')
  const [loading,setLoading]=useState(false)
  const running=useRef(false)
  const scope=useRef(data.snapshot)
  scope.current=data.snapshot
  const sendCandidates=useRef(onCandidates)
  sendCandidates.current=onCandidates
  const contour=mode==='contour'
  const sources=data.features.filter(feature=>feature.atlasId===atlasId&&feature.featureType==='terrain'&&!feature.archived)
  const source=sources.find(feature=>feature.id===terrain.sourceFeatureId)
  const climate=terrain.sea.trim()!==''||terrain.lapse.trim()!==''
  const validTerrain=!!source&&
    finite(terrain.edge,-30000,50000)&&finite(terrain.peak,-30000,50000)&&
    Number.isInteger(Number(terrain.edge))&&Number.isInteger(Number(terrain.peak))&&Number(terrain.edge)<Number(terrain.peak)&&
    (!climate||finite(terrain.sea,-200,250)&&finite(terrain.lapse,-30,30))
  const valid=!!recipe.prefix.trim()&&Number.isInteger(recipe.count)&&recipe.count>=1&&
    (contour?recipe.count<=6&&validTerrain:recipe.count<=9&&!!recipe.seed.trim())
  const ready=preview?.snapshot===data.snapshot?preview:undefined
  const locked=disabled||loading

  useEffect(()=>{sendCandidates.current([])},[data.snapshot,atlasId])
  function clear() {
    setPreview(undefined)
    onCandidates([])
    setError('')
  }
  function update(next:Partial<Recipe>){
    setRecipe({...recipe,...next});clear()
  }
  function parameters(next:Partial<TerrainParameters>) {
    setTerrain({...terrain,...next});clear()
  }
  async function generate(){
    if(running.current||disabled||!valid||(contour&&!source))return
    const effective:Recipe=contour&&source?{
      ...recipe,seed:'',featureType:'terrain',
      contour:{sourceFeatureId:source.id,sourceRevision:source.revision,edgeM:Number(terrain.edge),peakM:Number(terrain.peak),
        seaLevelC:climate?Number(terrain.sea):null,lapseCPerKm:climate?Number(terrain.lapse):null},
    }:recipe
    const {projectId,snapshot}=data
    running.current=true
    clear();setLoading(true)
    try{
      const result=await atlasNative.preview({projectId,snapshot,atlasId,recipe:effective})
      if(scope.current!==snapshot)return
      if(!result.token||result.candidates.length!==effective.count||result.candidates.some(item=>item.featureType!==effective.featureType))
        throw Error('生成预览未能核对。')
      setPreview({snapshot,recipe:effective,result});onCandidates(result.candidates)
    }catch(cause){
      if(scope.current===snapshot)setError(mapFailure(cause))
    }finally{
      running.current=false;setLoading(false)
    }
  }
  return <div className="map-marker-form atlas-editor">
    <h2>图面生成</h2>
    <p>确认后将预览对象加入当前图册。</p>
    <label>生成方法<select aria-label="图面生成方法" value={mode} disabled={locked}
      onChange={event=>{setMode(event.target.value as 'seed'|'contour');clear()}}>
      <option value="seed">种子生成</option><option value="contour">地形等高示意</option>
    </select></label>
    {!contour&&<label>种子<input aria-label="地图生成种子" maxLength={128} value={recipe.seed} readOnly={locked}
      onChange={e=>update({seed:e.target.value})}/></label>}
    <label>名称前缀<input aria-label="生成对象名称前缀" maxLength={160} value={recipe.prefix} readOnly={locked}
      onChange={e=>update({prefix:e.target.value})}/></label>
    {contour?<div className="atlas-analysis-body">
      <p>使用用户绘制的凸形地形区，向中心等比例收缩轮廓。海拔取值只采用下列假设参数。</p>
      <label>来源地形区<select aria-label="来源地形区" value={terrain.sourceFeatureId} disabled={locked}
        onChange={event=>parameters({sourceFeatureId:event.target.value})}>
        <option value="">选择现有地形区</option>
        {sources.map(feature=><option key={feature.id} value={feature.id}>{feature.name}</option>)}
      </select></label>
      {sources.length===0&&<p>先在图册绘制并保存一个凸形地形区。</p>}
      <label>边缘假设海拔（米）<input type="number" min="-30000" max="50000" value={terrain.edge}
        readOnly={locked} onChange={event=>parameters({edge:event.target.value})}/></label>
      <label>中心假设海拔（米）<input type="number" min="-30000" max="50000" value={terrain.peak}
        readOnly={locked} onChange={event=>parameters({peak:event.target.value})}/></label>
      <h3>温度情景</h3>
      <p>可以留空。填写两项后，仅计算随高度变化的参考温度。降水、风向与季节需另行设定。</p>
      <label>海平面参考温度（°C）<input type="number" min="-200" max="250" step="any" value={terrain.sea}
        readOnly={locked} onChange={event=>parameters({sea:event.target.value})}/></label>
      <label>温度递减率（°C/千米）<input type="number" min="-30" max="30" step="any" value={terrain.lapse}
        readOnly={locked} onChange={event=>parameters({lapse:event.target.value})}/></label>
    </div>:<label>生成类型<select aria-label="生成地理类型" value={recipe.featureType} disabled={locked}
      onChange={e=>update({featureType:e.target.value as FeatureType})}>
      {featureTypeList.map(kind=><option key={kind} value={kind}>{featureNames[kind]}</option>)}
    </select></label>}
    <label>数量<input aria-label="生成数量" min="1" max={contour?6:9} type="number" value={recipe.count} readOnly={locked}
      onChange={e=>update({count:Number(e.target.value)})}/></label>
    {error&&<p role="alert" className="map-error">{error}</p>}
    {ready&&<p role="status">已预览 {ready.result.candidates.length} 个未保存对象</p>}
    {ready&&contour&&<ul aria-label="等高与温度预览">{ready.result.candidates.map(candidate=>
      <li key={candidate.name}><strong>{candidate.name}</strong><p>{candidate.description}</p></li>)}</ul>}
    <div className="map-form-actions">
      <button type="button" onClick={onCancel} disabled={saving||loading}>取消生成</button>
      <button type="button" onClick={()=>void generate()} disabled={locked||!valid}>
        <Icon name="view" size={15}/>{loading?'正在生成…':'生成预览'}
      </button>
      <button type="button" className="map-primary" disabled={locked||!ready}
        onClick={()=>{if(ready)onConfirm(ready.recipe,ready.result.token)}}>确认生成</button>
    </div>
  </div>
}
