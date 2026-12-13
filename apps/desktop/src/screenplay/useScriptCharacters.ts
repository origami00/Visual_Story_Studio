import {useEffect,useState} from 'react'
import {castNative} from '../characters/native'
import type {CharacterOption} from './model'

type Roster={projectId:string;attempt:number;characters:readonly CharacterOption[];error:boolean}
const empty:readonly CharacterOption[]=[]

export function useScriptCharacters(projectId:string) {
  const [attempt,setAttempt]=useState(0)
  const [state,setState]=useState<Roster>()
  useEffect(()=>{
    let live=true
    castNative.load(projectId).then(directory=>{
      if(directory.projectId!==projectId||!Array.isArray(directory.characters)||
        directory.characters.some(character=>character.projectId!==projectId)) throw Error('INVALID_CHARACTER')
      const seen=new Set<string>()
      const characters=directory.characters.filter(character=>!character.archived).map(({id,name})=>{
        if(typeof id!=='string'||!/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(id)||typeof name!=='string'||
          name.trim()===''||seen.has(id))throw Error('INVALID_CHARACTER')
        seen.add(id)
        return {id,name}
      })
      if(live)setState({projectId,attempt,characters,error:false})
    }).catch(()=>{
      if(live)setState({projectId,attempt,characters:empty,error:true})
    })
    return ()=>{live=false}
  },[projectId,attempt])
  const roster=state?.projectId===projectId&&state.attempt===attempt?state:undefined
  return {characters:roster?.characters??empty,error:!!roster?.error,loading:!roster,
    refresh:()=>setAttempt(value=>value+1)}
}
