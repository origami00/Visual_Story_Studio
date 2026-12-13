import type { Edit, Variant, VariantHost } from './native'

// A lost response stays bound to one immutable request. When the desired text
// changes, resolve that request read-only before allocating a new command.
export class VariantSession {
  private base:Variant
  private unresolved?:Edit
  private writing=false
  constructor(initial:Variant,private host:VariantHost,private newId:()=>string) {
    if (!initial || !Number.isSafeInteger(initial.revision) || initial.revision<1 ||
        !Number.isSafeInteger(initial.blockRevision) || initial.blockRevision<1 || typeof initial.text!=='string') throw new Error('VARIANT_UNSUPPORTED')
    this.base=structuredClone(initial)
  }
  get current() {return this.base}
  get pending() {return !!this.unresolved}
  get busy() {return this.writing}
  dirty(text:string) {return this.pending || text!==this.base.text}
  private accept(value:Variant,request:Edit) {
    if (!value || value.id!==request.variantId || value.projectId!==request.projectId ||
        value.workId!==request.workId || value.nodeId!==request.nodeId || value.revision!==request.expectedRevision+1 ||
        value.text!==request.text || !Number.isSafeInteger(value.blockRevision) || value.blockRevision<1 ||
        (request.copyOnWrite ? (value.reference || value.ownerVariantId!==request.variantId || value.blockId===this.base.blockId || value.blockRevision!==1) :
          (value.reference || value.blockId!==this.base.blockId || value.blockRevision!==request.expectedBlockRevision+1))) throw new Error('INVALID_RECEIPT')
    this.base=structuredClone(value)
  }
  async save(text:string,copyOnWrite=false,restoreRevisionId:string|null=null):Promise<Variant> {
    if (this.writing) throw new Error('BUSY')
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
