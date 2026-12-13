import {useEffect, useLayoutEffect, useRef, useState} from 'react'
import {kindLabels, type Kind} from '../screenplay/model'
import type {ScriptSnapshot} from '../screenplay/session'
import {exchangeError, interchange, type ExportContext, type ExportPreview, type Format, type ImportPreview} from './api'
import {checkFidelity} from './fidelity'
import {FidelityPreview} from './FidelityPreview'
import './interchange.css'

export type InterchangeWorkspaceProps = {
  projectId: string
  workId: string
  documentId?: string | null
  documentRevision?: number | null
  initialMode?: 'import' | 'export'
  onClose: () => void
  onImported?: (snapshot: ScriptSnapshot) => void
  onDirtyChange?: (dirty: boolean) => void
}

const formatNames = {fountain: 'Fountain', fdx: 'Final Draft FDX'}

function Warnings({warnings}: {warnings: string[]}) {
  return warnings.length > 0 && <aside className="ix-warnings" aria-label="格式差异">
    <h4>格式差异</h4>
    <ul>{warnings.map((warning, index) => <li key={index}>{warning}</li>)}</ul>
  </aside>
}

export function InterchangeWorkspace({
  projectId, workId, documentId, documentRevision, initialMode = 'import', onClose, onImported, onDirtyChange,
}: InterchangeWorkspaceProps) {
  const [mode, setMode] = useState(initialMode)
  const [format, setFormat] = useState<Format>('fountain')
  const [source, setSource] = useState<ImportPreview>()
  const [target, setTarget] = useState<ExportPreview>()
  const [title, setTitle] = useState('')
  const [published, setPublished] = useState(false)
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const exportContext: ExportContext | undefined = documentId && typeof documentRevision === 'number'
    ? {projectId, workId, documentId, revision: documentRevision} : undefined
  const active = useRef(false)
  const operation = useRef(false)
  const generation = useRef(0)
  const importGrant = useRef<ImportPreview | undefined>(undefined)
  const exportGrant = useRef<ExportPreview | undefined>(undefined)
  const command = useRef('')
  const dirty = busy || Boolean(source) || Boolean(target && !published)

  function releaseImport() {
    if (importGrant.current) void interchange.release(importGrant.current.token).catch(() => {})
    importGrant.current = undefined
    command.current = ''
    setSource(undefined)
  }

  function releaseExport() {
    if (exportGrant.current) void interchange.release(exportGrant.current.token).catch(() => {})
    exportGrant.current = undefined
    setTarget(undefined)
    setPublished(false)
  }

  useLayoutEffect(() => {
    generation.current++
    releaseImport()
    releaseExport()
    setNotice('')
    setError('')
  }, [projectId, workId, documentId, documentRevision])

  useEffect(() => {
    active.current = true
    return () => {
      active.current = false
      if (importGrant.current) void interchange.release(importGrant.current.token).catch(() => {})
      if (exportGrant.current) void interchange.release(exportGrant.current.token).catch(() => {})
    }
  }, [])
  useEffect(() => { onDirtyChange?.(dirty) }, [dirty, onDirtyChange])
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange])

  async function perform(action: (stillCurrent: () => boolean) => Promise<void>) {
    if (operation.current) return
    operation.current = true
    const frame = generation.current
    const stillCurrent = () => active.current && frame === generation.current
    setBusy(true)
    setError('')
    setNotice('')
    try {
      await action(stillCurrent)
    } catch (error) {
      if (stillCurrent()) setError(exchangeError(error))
    } finally {
      operation.current = false
      if (active.current) setBusy(false)
    }
  }

  function pickFile() {
    void perform(async stillCurrent => {
      const picked = await interchange.inspect(projectId)
      if (!picked) return
      if (!stillCurrent()) {
        await interchange.release(picked.token)
        return
      }
      releaseImport()
      importGrant.current = picked
      command.current = crypto.randomUUID()
      setSource(picked)
      setTitle(picked.suggestedTitle)
    })
  }

  function importDocument() {
    if (!source || !title.trim() || !command.current) return
    void perform(async stillCurrent => {
      const result = await interchange.import(projectId, workId, source, title, command.current)
      if (!stillCurrent()) return
      if (result.projectId !== projectId || result.workId !== workId || result.kind !== 'screenplay') {
        throw new Error('INTERCHANGE_CHANGED')
      }
      releaseImport()
      setNotice(`已创建独立剧本《${result.title}》。`)
      onImported?.(result)
    })
  }

  function previewOutput() {
    if (!exportContext) return
    void perform(async stillCurrent => {
      const preview = await interchange.preview(exportContext, format)
      if (!stillCurrent()) {
        await interchange.release(preview.token)
        return
      }
      releaseExport()
      try {checkFidelity(preview.fidelity,preview.sourceSha256)}catch(e){await interchange.release(preview.token).catch(()=>{});throw e}
      exportGrant.current = preview
      setTarget(preview)
    })
  }

  function publish() {
    if (!target) return
    void perform(async stillCurrent => {
      const path = await interchange.publish(projectId, target.token)
      if (!stillCurrent() || !path) return
      setPublished(true)
      setNotice(`已创建 ${target.fileName}`)
    })
  }

  function changeMode(next: 'import' | 'export') {
    releaseImport()
    releaseExport()
    setMode(next)
    setNotice('')
    setError('')
  }

  return <section className="ix-workspace" aria-label="剧本格式交换">
    <header>
      <h2>剧本格式交换</h2>
      <button disabled={dirty} onClick={onClose}>关闭</button>
    </header>
    <div role="group" aria-label="交换方式" className="ix-actions">
      <button aria-pressed={mode === 'import'} disabled={dirty} onClick={() => changeMode('import')}>导入剧本</button>
      <button aria-pressed={mode === 'export'} disabled={dirty || !exportContext} onClick={() => changeMode('export')}>导出剧本</button>
    </div>
    {error && <p role="alert" className="ix-error">{error}</p>}
    {notice && <p role="status">{notice}</p>}
    {mode === 'import' ? <div className="ix-body">
      <p>选择 UTF-8 的 Fountain 或 Final Draft FDX 文件。确认后，VSS 会在当前作品内创建独立的剧本文稿。</p>
      <div className="ix-actions">
        <button disabled={busy} onClick={pickFile}>{source ? '重新选择文件' : '选择剧本文件'}</button>
      </div>
      {source && <section aria-labelledby="ix-import-preview" className="ix-preview">
        <h3 id="ix-import-preview">导入预览</h3>
        <p><strong>{source.source.fileName}</strong> · {formatNames[source.source.format]} · {source.sceneCount} 场 · {source.paragraphCount} 段</p>
        <label>独立剧本标题<input value={title} disabled={busy} onChange={event => setTitle(event.currentTarget.value)}/></label>
        <details><summary>来源校验值</summary><code>{source.source.sha256}</code></details>
        <ol aria-label="导入段落样本">
          {source.sample.map((paragraph, index) => <li key={index}>
            <strong>{kindLabels[paragraph.kind as Kind] ?? paragraph.kind}</strong>
            <p>{paragraph.text}</p>
          </li>)}
        </ol>
        <Warnings warnings={source.warnings}/>
        <div className="ix-actions">
          <button disabled={!title.trim() || busy} onClick={importDocument}>创建独立剧本</button>
          <button disabled={busy} onClick={() => { releaseImport(); setError('') }}>放弃预览</button>
        </div>
      </section>}
    </div> : <div className="ix-body">
      <p>{exportContext ? `使用当前剧本的保存版本 ${exportContext.revision}。` : '请打开已保存的剧本后导出。'}</p>
      <label>交换格式<select value={format} disabled={busy} onChange={event => {
        releaseExport()
        setFormat(event.currentTarget.value as Format)
        setNotice('')
        setError('')
      }}>
        <option value="fountain">Fountain</option>
        <option value="fdx">Final Draft FDX</option>
      </select></label>
      <div className="ix-actions"><button disabled={busy || !exportContext} onClick={previewOutput}>生成导出预览</button></div>
      {target && <section aria-labelledby="ix-export-preview" className="ix-preview">
        <h3 id="ix-export-preview">导出预览 · {target.fileName}</h3>
        <textarea aria-label="导出文本样本" readOnly value={target.sample}/>
        {target.truncated && <p>文件预览显示开头的部分文本。</p>}
        <FidelityPreview report={target.fidelity}/><Warnings warnings={target.warnings}/>
        <div className="ix-actions">
          <button disabled={busy || published} onClick={publish}>选择文件夹并另存</button>
          <button disabled={busy} onClick={() => { releaseExport(); setError('') }}>{published ? '清除预览' : '放弃预览'}</button>
        </div>
      </section>}
    </div>}
  </section>
}
