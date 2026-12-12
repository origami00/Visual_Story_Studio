// Offline real-consumer checks. A01 runs after the independent Python oracle.
import {readFile,lstat,realpath,writeFile} from 'node:fs/promises'
import {resolve,dirname,basename,join,sep} from 'node:path'
import {pathToFileURL} from 'node:url'
import {createHash} from 'node:crypto'
import {execFile} from 'node:child_process'
import {promisify} from 'node:util'
import assert from 'node:assert/strict'
import {chromium} from 'playwright'
const run=promisify(execFile), sha=b=>createHash('sha256').update(b).digest('hex')
const manifest=resolve(process.argv[2]||'export-manifest.json'), root=dirname(manifest)
const suffix=process.argv[3]??''
assert(/^[a-zA-Z0-9-]*$/.test(suffix))
const report={schema:1,complete:false,files:[],error:null}
let browser
async function safe(path){
  assert.equal(await realpath(path),path,'redirected path')
  let p=path
  while(p!==dirname(p)){assert.equal((await lstat(p)).isSymbolicLink(),false);p=dirname(p)}
  const s=await lstat(path);assert(s.isFile()&&s.nlink===1);return readFile(path)
}
const json=async p=>JSON.parse((await safe(p)).toString('utf8'))
function prose(t,o){
  if(o.indent)t=t.split(/(\r\n|\r|\n)/).map((v,i)=>i%2||!v||/^\s/u.test(v)?v:'　　'+v).join('')
  return o.lineEnding==='original'?t:t.replace(/\r\n|\r|\n/g,o.lineEnding==='crlf'?'\r\n':'\n')
}
function texts(n){if(typeof n==='string')return n;if(Array.isArray(n))return n.map(texts).join('');if(!n)return '';if(n.t==='Str')return n.c;if(n.t==='Space')return ' ';if(['SoftBreak','LineBreak'].includes(n.t))return '\n';return texts(n.c)}
try{
  const m=await json(manifest), ui=await json(join(root,'results.json')), verified=await json(join(root,'export-verification.json'))
  assert.equal(basename(root),'vss-writing-'+m.exercise);assert.equal(m.schema,1)
  assert(ui.complete&&verified.complete&&ui.exercise===m.exercise&&verified.exercise===m.exercise)
  assert.equal(ui.exeSha256,verified.exeSha256)
  assert.equal(ui.export.manifestSha256,sha(await safe(manifest)))
  report.exercise=m.exercise
  report.exeSha256=ui.exeSha256
  const seen=new Set()
  for(const c of m.cases){
    if(!['html','markdown','epub'].includes(c.options.format))continue
    assert(verified.cases.some(v=>v.name===c.name&&v.valid))
    for(let i=0;i<c.files.length;i++){
      const f=c.files[i];assert(/^副本\//u.test(f.path)&&!/[\\:]/u.test(f.path)&&!f.path.split('/').some(p=>['','.','..'].includes(p)))
      assert(!seen.has(f.path));seen.add(f.path)
      const path=resolve(root,...f.path.split('/'));assert(path.startsWith(root+sep))
      const bytes=await safe(path);assert.equal(bytes.length,f.bytes);assert.equal(sha(bytes),f.sha256)
      const chapters=c.options.split?[c.chapters[i]]:c.chapters
      const o=c.options, expected=chapters.map(ch=>prose(ch.text,o))
      const result={path:f.path,sha256:f.sha256,format:o.format,valid:false}
      report.files.push(result)
      if(o.format==='html'){
        browser??=await chromium.launch({channel:'msedge',headless:true})
        const context=await browser.newContext({javaScriptEnabled:false,offline:true})
        await context.route('**/*',route=>route.request().url().startsWith('file:')?route.continue():route.abort())
        const page=await context.newPage()
        try{
          await page.goto(pathToFileURL(path).href)
          assert.equal(await page.locator('script,iframe,object,embed').count(),0)
          assert.deepEqual(await page.locator('main .prose').allTextContents(),expected)
          const titles=[...(o.includeWork?[m.work]:[]),...(o.includeChapter?chapters.map(ch=>ch.title):[])]
          assert.deepEqual(await page.locator('main h1,main h2').allTextContents(),titles)
          assert.deepEqual(await page.locator('main section').evaluateAll(ns=>ns.map(n=>n.id)),chapters.map((_,j)=>'chapter-'+(j+1)))
          result.layout=await page.locator('main .prose').evaluateAll(ns=>ns.map(n=>({width:n.getBoundingClientRect().width,height:n.getBoundingClientRect().height,whiteSpace:getComputedStyle(n).whiteSpace,font:getComputedStyle(n).fontFamily})))
          assert(result.layout.every(v=>v.width>0&&v.height>0&&['pre','pre-wrap','break-spaces'].includes(v.whiteSpace)))
          const count=chapters.length-1
          assert.equal(await page.locator('main .chapter-gap').count(),o.separation==='blank'?count:0)
          assert.equal(await page.locator('main .chapter-rule').count(),o.separation==='rule'?count:0)
          result.glyphVerification='layout and screenshot; glyph identity requires human screenshot review'
          // Keep memory bounded on novel-length books. Inspect every section
          // above, then sample the first, Unicode-heavy and last chapters.
          result.screenshots=[]
          for(const ix of new Set([0,Math.min(1,chapters.length-1),chapters.length-1])){
            await page.locator('main section').nth(ix).evaluate(n=>n.scrollIntoView({block:'start'}))
            const screenshot=join(root,'reader-edge'+suffix+'-'+report.files.length+'-'+(ix+1)+'.png')
            const image=await page.screenshot()
            await writeFile(screenshot,image,{flag:'wx'})
            result.screenshots.push({name:basename(screenshot),sha256:sha(image)})
          }
        }finally{await context.close()}
      }else{
        const {stdout}=await run('F:\\anacoda\\Library\\bin\\pandoc.exe',['--sandbox','--preserve-tabs','--from',o.format==='markdown'?'markdown':'epub','--to','json',path],{windowsHide:true,maxBuffer:64*1024*1024,timeout:60000})
        const ast=JSON.parse(stdout)
        const blocks=nodes=>nodes.flatMap(b=>b.t==='Div'?blocks(b.c[1]):[b])
        const headers=blocks(ast.blocks).filter(b=>b.t==='Header').map(b=>texts(b.c[2]))
        const titles=[...(o.includeWork?[m.work]:[]),...(o.includeChapter?chapters.map(ch=>ch.title):[])]
        assert.deepEqual(headers,titles)
        if(o.format==='markdown')assert.deepEqual(ast.blocks.filter(b=>b.t==='CodeBlock').map(b=>b.c[1]),expected)
        else{
          result.losslessBoundary='Python independently compares the complete decoded text. Pandoc normalizes whitespace. Its AST is compared separately.'
          const extracted=texts(ast.blocks).replace(/\s/gu,'')
          for(const text of expected)assert(extracted.includes(text.replace(/\s/gu,'')),'pandoc lost or changed non-whitespace prose')
        }
        result.astSha256=sha(Buffer.from(stdout));result.blockTypes=ast.blocks.map(b=>b.t)
      }
      result.valid=true
    }
  }
  for(const fmt of ['html','markdown','epub'])assert(report.files.some(f=>f.format===fmt),'missing reader format '+fmt)
  report.complete=true
}catch(e){report.error=e.stack||String(e)}finally{
  await browser?.close()
  const output=JSON.stringify(report,null,2)
  await writeFile(join(root,'interchange-reader-verification'+suffix+'.json'),output,{flag:'wx'})
  console.log(output)
}
process.exitCode=report.complete?0:1
