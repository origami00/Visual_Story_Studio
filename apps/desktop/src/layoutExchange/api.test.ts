import {describe,it,expect,vi} from 'vitest'
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}))
import {checkedPreview,checkedTemplate,publicName,type Preview} from './api'
const base=():Preview=>({token:'00000001-0000-4000-8000-000000000000',sha256:'a'.repeat(64),bytes:210,template:{name:'共享布局',layout:{id:'split-1',axis:'x',ratio:.5,first:{id:'script',kind:'script'},second:{id:'pane-3',kind:'preview'}}}})
describe('portable device layout boundary',()=>{
 it('accepts the native neutral tree without project or editor targets',()=>{expect(checkedPreview(base())).toEqual(base())})
 it('rejects unredacted IDs, targets, unknown roles and duplicate regions',()=>{
  for(const mutate of [(p:Preview)=>{if('axis'in p.template.layout)p.template.layout.second.id='project-private-id'},(p:Preview)=>{Object.assign(p.template,{task:{projectId:'secret'}})},(p:Preview)=>{if('axis'in p.template.layout)Object.assign(p.template.layout.first,{chapterId:'secret'})},(p:Preview)=>{if('axis'in p.template.layout)Object.assign(p.template.layout.second,{kind:'plugin'})},(p:Preview)=>{if('axis'in p.template.layout)p.template.layout.second.id='script'}]){const p=base();mutate(p);expect(()=>checkedPreview(p)).toThrow('LAYOUT_EXCHANGE_INVALID')}
 })
 it('requires a bounded digest-bearing native preview',()=>{for(const patch of [{bytes:32769},{bytes:-1},{bytes:.2},{sha256:'../path'},{token:'filename.json'},{path:'C:/private'}])expect(()=>checkedPreview({...base(),...patch})).toThrow('LAYOUT_EXCHANGE_INVALID')})
 it('rejects absent primaries and invalid ratios',()=>{const p=base();if('axis'in p.template.layout)p.template.layout.ratio=NaN;expect(()=>checkedTemplate(p.template)).toThrow();expect(()=>checkedTemplate({name:'共享布局',layout:{id:'pane-1',kind:'tree'}})).toThrow()})
 it('bounds public labels independently of a local filename',()=>{for(const s of ['', 'C:\\private', '/home/private', 'a\nprivate', '<script>x</script>', 'x\u202ey', '🎬'.repeat(21)])expect(publicName(s)).toBe(false);expect(publicName('公开分享 · 写作 01')).toBe(true);expect(publicName('🎬'.repeat(20))).toBe(true)})
})
