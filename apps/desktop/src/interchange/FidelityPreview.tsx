import {kindLabels,type Kind} from '../screenplay/model'
import {visibleWhitespace,type FidelityReport,type FidelitySample} from './fidelity'
const names={kind:'段落类型',text:'文字与空白',sceneNumber:'场号',speaker:'显示人物名',delivery:'语气提示',paragraph:'段落增减'}
function Sample({sample,label}:{sample:FidelitySample|null;label:string}){return <section aria-label={label}><strong>{label}{sample?' · '+(kindLabels[sample.kind as Kind]??sample.kind):''}</strong>{sample?<><pre>{sample.leadingOmitted?'…':''}{visibleWhitespace(sample.text)}{sample.trailingOmitted?'…':''}</pre><dl>{sample.sceneNumber!==null&&<><dt>场号</dt><dd>{visibleWhitespace(sample.sceneNumber)}</dd></>}{sample.speaker!==null&&<><dt>显示人物名</dt><dd>{sample.speaker}</dd></>}{sample.delivery!==null&&<><dt>语气提示</dt><dd>{sample.delivery}</dd></>}</dl></>:<p>此位置没有段落。</p>}</section>}
export function FidelityPreview({report}:{report:FidelityReport}){return <section className="ix-fidelity" aria-label="导出回读保真" data-fidelity={report.status}>
 <h4>导出回读保真</h4><p>与当前保存稿核对完整导出文件的文字、段落类型、场号和对白分组。分页、字体和项目关联请查看格式差异。</p>
 <strong role="status">{report.status==='matched'?'文字与基本段落回读一致':report.status==='differences'?'发现文字或段落差异':'本次未完成回读核验'}</strong>
 {report.returnedParagraphs!==null&&<p>保存稿 {report.sourceParagraphs} 段 · 回读 {report.returnedParagraphs} 段{report.changedParagraphs>0&&' · '+report.changedParagraphs+' 个位置有差异'}</p>}
 {report.status==='unavailable'&&<p>回读未能在当前限额内完成，请另行核对目标文件。</p>}
 {!!report.examples.length&&<details><summary>查看具体差异</summary><p>按两边现有段落顺序对照；合并或拆分可能影响后续位置。␍ 表示回车，↵ 表示换行，⇥ 表示制表符。省略号表示样本以外仍有文字。</p>{report.examples.map(e=><article key={e.paragraph}><h5>第 {e.paragraph} 段 · {e.fields.map(f=>names[f]).join('、')}</h5><div className="ix-fidelity-pair"><Sample label="保存稿" sample={e.before}/><Sample label="目标格式回读" sample={e.after}/></div></article>)}{report.truncated&&<p>这里只展示前 {report.examples.length} 个差异位置，请结合完整文件核对。</p>}</details>}
 </section>}
