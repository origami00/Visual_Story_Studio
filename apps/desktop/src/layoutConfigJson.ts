// JSON.parse alone silently replaces duplicate version/identity fields.
// Scan bounded input first; preserve the original Storage string on rejection.
export function uniqueConfigJson(raw:string,maxLength:number):unknown{
 if(raw.length>maxLength)throw Error('配置超出读取限制')
 let i=0,nodes=0
 const ws=()=>{while(i<raw.length&&/[\x20\t\r\n]/.test(raw[i]))i++}
 function string(){const start=i++;while(i<raw.length){if(raw[i]==='\\'){i+=2;continue}if(raw[i++]==='"')return JSON.parse(raw.slice(start,i)) as string}throw Error('配置字符串不完整')}
 function value(depth:number):void{
  ws();if(depth>64||++nodes>50000)throw Error('配置结构超出限制')
  const c=raw[i]
  if(c==='"'){string();return}
  if(c==='{'||c==='['){const object=c==='{',end=object?'}':']',keys=new Set<string>();i++;ws();if(raw[i]===end){i++;return}while(i<raw.length){if(object){if(raw[i]!=='"')throw Error('配置字段无效');const key=string();if(keys.has(key))throw Error('配置字段重复');keys.add(key);ws();if(raw[i++]!==':')throw Error('配置字段无效')}value(depth+1);ws();if(raw[i]===end){i++;return}if(raw[i++]!==',')throw Error('配置结构无效');ws()}throw Error('配置结构不完整')}
  const token=/^(?:true|false|null|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)/.exec(raw.slice(i));if(!token)throw Error('配置值无效');i+=token[0].length
 }
 value(0);ws();if(i!==raw.length)throw Error('配置含有额外数据');return JSON.parse(raw)
}
