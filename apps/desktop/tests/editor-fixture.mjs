// Synthetic in-memory Tauri adapter. Never opens a database or writes a manuscript.
export function initializeEditorFixture() {
    const callbacks = new Map()
    let serial=0
    const work={id:'w',documentId:'d',title:'合成作品',sectioned:true,revision:4,updatedAt:1,chapters:[
      {id:'a',title:'甲章',text:'首\r\n甲\rX\n乙X\r\n尾',archived:false,updatedAt:1},
      {id:'b',title:'乙章',text:'X X',archived:false,updatedAt:1}]}
    const project={id:'p',title:'合成项目',path:'/synthetic',works:[work]}
    const state=window.__vssFixture={project,calls:[],failSave:false,closed:false,close:()=>callbacks.get(1)?.({})}
    window.__TAURI_INTERNALS__={
      transformCallback(callback){const id=++serial;callbacks.set(id,callback);return id},
      unregisterCallback(id){callbacks.delete(id)},
      async invoke(cmd,args={}) {
        state.calls.push({cmd,args:structuredClone(args)})
        if(cmd==='plugin:event|listen')return 1
        if(cmd==='mark_editor_ready')return
        if(cmd==='list_projects')return [{id:'p',title:'合成项目',path:'/synthetic'}]
        if(cmd==='open_recent')return structuredClone(project)
        if(cmd==='undo_candidate')return null
        if(cmd==='history_list')return []
        if(cmd==='replace_chapters'){
          if(!state.replaceKey){
            state.replaceKey=args.request.commandId
            work.chapters[0].text='首\r\n甲\r\n\n乙\r\n尾';work.revision++
            throw Error('MIGRATION_COMMIT_UNKNOWN')
          }
          if(state.replaceKey!==args.request.commandId)throw Error('IDEMPOTENCY_KEY_REUSED')
          return structuredClone(work)
        }
        if(cmd==='stage_checkpoint')return
        if(cmd==='save_document'){
          if(state.failSave)throw Error('MIGRATION_SQL_FAILED')
          const save=()=>{
            work.chapters.find(c=>c.id===args.request.chapterId).text=args.request.text
            return ++work.revision
          }
          if(state.deferSave) return new Promise(resolve=>{state.releaseSave=()=>resolve(save())})
          return save()
        }
        if(cmd==='confirm_close'){state.closed=true;return}
        if(cmd==='writing_activity')return {schema:1,query:args.request,dayComplete:true,sessionComplete:true,operations:[]}
        throw Error('unexpected mock command '+cmd)
      }
    }
}
