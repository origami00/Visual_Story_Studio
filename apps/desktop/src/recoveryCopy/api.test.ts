import{expect,it}from'vitest'
import{validPage,type TextPage}from'./api'
const page:TextPage={title:'合成',text:'原🙂\r\n',sha256:'a'.repeat(64),bytes:20,utf16Units:10,start:0,end:5,nextStart:5}
it('keeps exact page offsets and rejects surrogate fragments and inconsistent continuation',()=>{expect(validPage(page,0)).toBe(page);for(const bad of[{...page,start:1},{...page,end:4},{...page,nextStart:6},{...page,text:'原\ud800\r\n',end:4},{...page,sha256:'not-a-hash'},{...page,bytes:1},{...page,nextStart:null},{...page,bytes:Number.NaN}])expect(()=>validPage(bad,0)).toThrow('RECOVERY_COPY_INVALID')})
