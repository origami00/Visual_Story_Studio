import { describe, expect, it } from 'vitest'
import type { Project, Work } from '../native'
import {sourceError} from './split'
import {editorText, pasteEditorText} from '../lineEndings'
import { byteLimit, checkedSource, confirmImport, inspectChapters, refused, workNameError, type Request } from './model'
import { searchRisks } from './longReview'

const title = '纸上来信'
const sample = '第一章\r\n　纸上的𠮷字。\n\r未完。\r'
const utf8 = new TextEncoder().encode(sample).length
const uuid = () => crypto.randomUUID()
function fixture() {
  const before: Project = { id: uuid(), title: '试写', path: 'Synthetic', works: [] }
  const request: Request = { commandId: uuid(), name: title, chapters: [
    { title: '北岸', text: sample }, { title: '北岸', text: '接下来' }, { title: '终章', text: '' },
  ] }
  const work: Work = {
    id: uuid(), title, documentId: uuid(), revision: 1, sectioned: true, updatedAt: 1,
    chapters: request.chapters.map(c => ({ ...c, id: uuid(), archived: false, updatedAt: 1 })),
  }
  const after: Project = { ...before, works: [structuredClone(work)], drafts:[], creativeDrafts:[], scripts:[],
    manuscriptDocuments:[{documentId:work.documentId,workId:work.id,title:'正文',kind:'novel'}] }
  return { before, request, work, after }
}

describe('确认作者选择的只读快照', () => {
  it('全选或局部粘贴均使用剪贴板提供的换行，保留选择外的字符', () => {
    const raw='首行\r\n𠮷\n落款\r'
    const replacement='首行\n𠮷\r落款\r\n'
    expect(pasteEditorText(raw,0,editorText(raw).length,replacement)).toBe(replacement)
    expect(pasteEditorText(raw,3,6,'中段\r')).toBe('首行\r\n中段\r落款\r')
    expect(pasteEditorText('甲\r乙',2,2,'\n')).toBe('甲\r\n\n乙')
    expect(pasteEditorText('甲\n乙',1,1,'\r')).toBe('甲\r\n\n乙')
  })
  it.each([
    ['UTF-8', utf8], ['UTF-8 BOM', utf8 + 3], ['UTF-16 LE', sample.length * 2 + 2], ['UTF-16 BE', sample.length * 2 + 2],
  ])('保留 %s 的换行、末尾空行及增补字符，不透传多余字段', (encoding, bytes) => {
    const input = { fileName: '长篇 01.MARKDOWN', encoding, bytes, text: sample }
    expect(checkedSource({ ...input, other: 'omit' })).toEqual({ ...input, format: 'md' })
    expect(checkedSource({ ...input, fileName: '书.TXT' }).format).toBe('txt')
    expect(() => checkedSource({ ...input, bytes: bytes - 1 })).toThrow()
  })
  it('拒绝路径、错误格式、无效字符、无内容和超限文本', () => {
    for (const defect of [null, 'a', { fileName: '../a.txt' }, { fileName: 'X:\\a.txt' }, { fileName: 'a.md.exe' },
      { fileName: 'a:1.md' }, { fileName: '换\n行.txt' }, { bytes: -1 }, { bytes: Infinity }, { encoding: 'utf-8' }]) {
      const valid = { fileName: 'A.md', encoding: 'UTF-8', bytes: utf8, text: sample }
      expect(() => checkedSource(defect && typeof defect === 'object' ? { ...valid, ...defect } : defect)).toThrow()
    }
    for (const invalid of ['\ufeff \r\n　', '\0a', 'a\udc00', '\ud800']) expect(sourceError(invalid)).not.toBe('')
    const boundary = '𠮷'.repeat(byteLimit / 4)
    expect(sourceError(boundary)).toBe('')
    expect(sourceError(boundary + 'a')).toContain('8 MiB')
    expect(() => checkedSource({fileName:'A.md',encoding:'UTF-8 BOM',text:boundary,bytes:byteLimit+3})).toThrow()
  })
  it('章名按码点核对，同名章与空章占据各自位置', () => {
    const { request } = fixture()
    expect(inspectChapters(request.chapters)).toEqual({ parts: request.chapters, repeated: 2, empty: 1, bytes: utf8 + 9 })
    expect(inspectChapters([{title:'　北岸 ',text:sample}]).parts[0]).toEqual({ title:'北岸',text:sample })
    const part = { title: '续', text: '甲' }
    expect(inspectChapters(Array(2000).fill(part)).parts.length).toBe(2000)
    expect(() => inspectChapters(Array(2001).fill(part))).toThrow()
    expect(() => inspectChapters([])).toThrow()
    for (const patch of [{title:''}, {title:'\uffff'}, {title:'甲'.repeat(101)}, {text:'\r　'}, {text:'\0甲'}, {text:'\ud800'}]) {
      expect(() => inspectChapters([{...part,...patch}])).toThrow()
    }
    expect(() => inspectChapters([part,{...part,text:'a'.repeat(byteLimit-2)}])).toThrow()
    expect(inspectChapters([part,{...part,text:'a'.repeat(byteLimit-3)}]).bytes).toBe(byteLimit)
  })
  it('超出检索上限的判断按单章编码和转义计算，仍可导入', () => {
    const full = {title:'长稿',text:'a'.repeat(byteLimit - 11)}
    // Even a body whose JSON fits exactly leaves no space for the heading
    // and native search context in the same record.
    expect(searchRisks([full])).toEqual([{index:0,risk:'over'}])
    expect(searchRisks([{...full,text:'a'.repeat(byteLimit-128)}])).toEqual([{index:0,risk:'over'}])
    const tabs = '\t'.repeat(byteLimit / 2)
    const part = {title:'上',text:'行' + tabs}
    expect(searchRisks(inspectChapters([part]).parts)).toEqual([{index:0,risk:'over'}])
    expect(searchRisks([0,1].map(() => ({...part,text:tabs.slice(1, byteLimit/4)})))).toEqual([])
    for (const ch of ['\x0b','\x7f','\ufffe','\uffff']) {
      expect(() => inspectChapters([{...part,text:'甲'+ch}])).toThrow()
    }
  })
  it('作品名使用现有名称约束及 SQLite 的 ASCII 大小写规则', () => {
    const { work } = fixture()
    expect(workNameError('𠮷'.repeat(100),[])).toBe('')
    expect(workNameError('𠮷'.repeat(101),[])).toBeTruthy()
    expect(workNameError(' A', [{...work,title:'a'}])).toContain('同名')
    expect(workNameError(' É ', [{...work,title:'é'}])).toBe('')
    for (const name of ['\ufeff', '\ufffe', '\uffff','\r章', ' \t ', '　', '']) expect(workNameError(name,[])).toBeTruthy()
  })
})

describe('从独立读回的作品接管编辑器', () => {
  it('精确匹配后进入首章', () => {
    const { before, request, work, after } = fixture()
    expect(confirmImport(before,request,work,after)).toEqual({project:after,documentId:work.documentId,chapterId:work.chapters[0].id})
  })
  it('拒绝指向旧作品、错项目、重复条目或有待恢复草稿的回执', () => {
    const { before, request, work, after } = fixture()
    for (const next of [{...after,id:uuid()}, {...after,works:[]}, {...after,works:[work,work]}, {...after,drafts:[{}]}]) {
      expect(() => confirmImport(before,request,work,next as Project)).toThrow()
    }
    expect(() => confirmImport({...before,works:[work]},request,work,after)).toThrow()
    const collision={...work,id:uuid(),documentId:uuid()}
    expect(() => confirmImport({...before,works:[collision]},request,work,after)).toThrow()
  })
  it('草稿列表和文稿目录缺失或形状错误时不能打开写作区', () => {
    const {before,request,work,after}=fixture()
    for (const key of ['drafts','creativeDrafts','scripts','manuscriptDocuments']) {
      for(const value of [undefined,null,{}, {0:{},length:0},[{}]]) {
        expect(()=>confirmImport(before,request,work,{...after,[key]:value})).toThrow()
      }
    }
    const [doc]=after.manuscriptDocuments!
    for(const manuscriptDocuments of [[],[doc,doc],[{...doc,workId:uuid()}]]) {
      expect(()=>confirmImport(before,request,work,{...after,manuscriptDocuments})).toThrow()
    }
  })
  it('整份项目交回编辑器之前核对旧稿，允许前端时间不同和作品列表重排', () => {
    const {before,request,work,after}=fixture()
    const prior=[fixture().work,fixture().work]
    prior[1].id=prior[0].id
    before.works=prior
    after.works.push(...structuredClone(prior).reverse())
    after.manuscriptDocuments!.push(...prior.map(w=>({documentId:w.documentId,workId:w.id,title:'正文',kind:'novel' as const})))
    after.works[1].updatedAt++
    after.works[2].chapters[0].updatedAt++
    expect(confirmImport(before,request,work,after).documentId).toBe(work.documentId)
    const changes: ((old:Work)=>void)[]=[
      w=>{w.revision++}, w=>{w.title+='改'}, w=>{w.sectioned=false}, w=>{w.id=uuid()},
      w=>{w.chapters[1].text='旧稿的过期响应'}, w=>{w.chapters[0].archived=true},
      w=>{w.chapters[1].id=uuid()}, w=>{w.chapters[1].title+='甲'}, w=>{w.chapters.pop()},
      w=>{w.chapters.reverse()}, w=>{w.documentId=prior[0].documentId},
    ]
    for(const change of changes) {
      const next=structuredClone(after)
      change(next.works[1])
      expect(()=>confirmImport(before,request,work,next)).toThrow()
    }
    expect(()=>confirmImport(before,request,work,{...after,works:[work]})).toThrow()
    expect(()=>confirmImport(before,request,work,{...after,path:'不同目录'})).toThrow()
  })
  it('核对回执和实际作品的每一章，包括同名章调序、尾字符或换行差异', () => {
    const mutations: ((value: Work)=>void)[] = [
      w=>{w.revision++}, w=>{w.title+='一'}, w=>{w.updatedAt++}, w=>{w.sectioned=false}, w=>{w.documentId=uuid()},
      w=>{w.id=uuid()}, w=>{w.chapters.pop()}, w=>{w.chapters[0].archived=true}, w=>{w.chapters[1].title+='。'},
      w=>{w.chapters[0].text=sample.replace('\r\n','\n')}, w=>{w.chapters[0].text=sample.trimEnd()},
      w=>{w.chapters[1].id=w.chapters[0].id}, w=>{w.chapters[0].updatedAt++},
      w=>{[w.chapters[0],w.chapters[1]]=[w.chapters[1],w.chapters[0]]},
    ]
    for (const change of mutations) {
      const { before, request, work, after } = fixture()
      const changed=structuredClone(work)
      change(changed)
      expect(()=>confirmImport(before,request,changed,after)).toThrow()
      expect(()=>confirmImport(before,request,work,{...after,works:[changed]})).toThrow()
    }
  })
  it('只有明确未提交的错误可以回到可编辑状态', () => {
    for (const code of ['PROJECT_BUSY','IMPORT_TEXT_NUL','IMPORT_INVALID_NAME','MIGRATION_SQL_FAILED']) expect(refused(code)).toBeTruthy()
    for (const code of ['MIGRATION_COMMIT_UNKNOWN','IDEMPOTENCY_KEY_REUSED','HISTORY_INVALID','__proto__','其他错误',null,['PROJECT_BUSY'],{message:'PROJECT_BUSY'},Object.create(null)]) expect(refused(code)).toBeUndefined()
  })
})
