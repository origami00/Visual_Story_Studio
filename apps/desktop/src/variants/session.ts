import { DraftQueue } from '../draftQueue'
import { applyEditorChange, editorText } from '../lineEndings'
import type { Edit, Variant, VariantHost } from './native'

// A lost response stays bound to one immutable request. When the desired text
// changes, resolve that request read-only before allocating a new command.
export class VariantSession {
  private base:Variant
  private savedView:string
  private unresolved?:Edit
  private writing=false
  private readonly drafts=new DraftQueue()
  constructor(initial:Variant,private host:VariantHost,private newId:()=>string) {
    if (!initial || !Number.isSafeInteger(initial.revision) || initial.revision<1 ||
        !Number.isSafeInteger(initial.blockRevision) || initial.blockRevision<1 || typeof initial.text!=='string') throw new Error('VARIANT_UNSUPPORTED')
    this.base=structuredClone(initial)
    this.savedView=editorText(initial.text)
  }
  get current() {return this.base}
  get pending() {return !!this.unresolved}
  get busy() {return this.writing}
  get released(){return this.drafts.closed}
  dirty(text:string) {return this.pending || text!==this.base.text}
  edit(previous:string, value:string) {
    // A textarea exposes LF only. Undoing a full replacement must restore
    // the exact saved bytes, even if the intermediate draft was one line.
    return value===this.savedView ? this.base.text : applyEditorChange(previous,value)
  }
  private accept(value:Variant,request:Edit) {
    if (!value || value.id!==request.variantId || value.projectId!==request.projectId ||
        value.workId!==request.workId || value.nodeId!==request.nodeId || value.revision!==request.expectedRevision+1 ||
        value.text!==request.text || !Number.isSafeInteger(value.blockRevision) || value.blockRevision<1 ||
        (request.copyOnWrite ? (value.reference || value.ownerVariantId!==request.variantId || value.blockId===this.base.blockId || value.blockRevision!==1) :
          (value.reference || value.blockId!==this.base.blockId || value.blockRevision!==request.expectedBlockRevision+1))) throw new Error('INVALID_RECEIPT')
    this.base=structuredClone(value)
    this.savedView=editorText(value.text)
  }
  private queueDraft(text:string,copyOnWrite:boolean){
    if(!this.host.stage)return Promise.resolve(false)
    const base=this.base
    const request:Edit={projectId:base.projectId,workId:base.workId,nodeId:base.nodeId,variantId:base.id,expectedRevision:base.revision,expectedBlockRevision:base.blockRevision,text,copyOnWrite:base.reference&&copyOnWrite,restoreRevisionId:null,commandId:this.newId()}
    return this.drafts.stage(()=>this.host.stage!(request),()=>this.base.revision===base.revision&&this.base.blockRevision===base.blockRevision)
  }
  async checkpoint(text:string,copyOnWrite=false){
    if(this.writing||this.drafts.closed||!this.host.stage)return false
    if(this.unresolved){
      this.writing=true
      try{const request=this.unresolved;const saved=await this.host.check(structuredClone(request));if(saved!==null)this.accept(saved,request);this.unresolved=undefined}finally{this.writing=false}
    }
    return this.queueDraft(text,copyOnWrite)
  }
  releaseDraft(){return this.drafts.release(async()=>{await this.host.clear?.(this.base)})}
  async save(text:string,copyOnWrite=false,restoreRevisionId:string|null=null):Promise<Variant> {
    if (this.writing||this.drafts.closed) throw new Error('BUSY')
    this.writing=true
    try {
      const old=this.unresolved
      if (old && (old.text!==text || old.copyOnWrite!==(this.base.reference && copyOnWrite) || old.restoreRevisionId!==restoreRevisionId)) {
        const result=await this.host.check(structuredClone(old))
        if (result!==null) this.accept(result,old)
        this.unresolved=undefined
      }
      if (!this.unresolved) {
        if (this.base.reference && !copyOnWrite && text!==this.base.text) throw new Error('READ_ONLY')
        if(this.host.stage)await this.queueDraft(text,copyOnWrite)
        const v=this.base
        this.unresolved={projectId:v.projectId,workId:v.workId,nodeId:v.nodeId,variantId:v.id,
          expectedRevision:v.revision,expectedBlockRevision:v.blockRevision,text,
          copyOnWrite:v.reference && copyOnWrite,restoreRevisionId,commandId:this.newId()}
      }
      const request=this.unresolved
      const result=await this.host.save(structuredClone(request))
      this.accept(result,request)
      this.unresolved=undefined
      return structuredClone(this.base)
    } finally {this.writing=false}
  }
}
