// One editing lease serializes native recovery writes. Releasing the lease waits
// for all dispatched stages before clearing the native slot, then stops staging.
export class DraftQueue {
  private tail:Promise<unknown>=Promise.resolve()
  private closing=false
  private released?:Promise<void>
  get closed(){return this.closing}
  stage(write:()=>Promise<void>,valid:()=>boolean=()=>true):Promise<boolean>{
    const next=this.tail.catch(()=>undefined).then(async()=>{
      if(this.closing||!valid())return false
      await write();return true
    })
    this.tail=next
    return next
  }
  release(clear:()=>Promise<void>):Promise<void>{
    if(this.released)return this.released
    this.closing=true
    this.released=this.tail.catch(()=>undefined).then(clear).catch(error=>{
      this.closing=false;this.released=undefined;throw error
    })
    return this.released
  }
}
