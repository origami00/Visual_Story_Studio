import {useEffect, useLayoutEffect, useRef, useState} from 'react'
import {native} from '../native'
import {extensionError, extensions, type Catalog, type ChapterContext, type InstalledExtension, type Manifest, type Preview, type Selection, type Finding, type ReviewLocation} from './api'
import {checkedLocation,describeRule} from './reviewLocation'
import './extensions.css'

export type ExtensionsWorkspaceProps = {
  projectId?: string | null
  documentId?: string | null
  chapterId?: string | null
  documentRevision?: number | null
  onClose: () => void
  onDirtyChange?: (dirty: boolean) => void
  onLocate?:(target:ReviewLocation,confirm?:()=>Promise<ReviewLocation|null>)=>void|Promise<void>
}

type Confirmation = {kind: 'install'; choice: Selection} | {kind: 'enable' | 'remove'; entry: InstalledExtension}

function describeAction(manifest: Manifest) {
  return manifest.action.kind === 'review' ? '正文审校' : '文本格式化'
}

function Details({manifest}: {manifest: Manifest}) {
  return <>
    <dl className="ext-details">
      <dt>发布者（声明）</dt><dd>{manifest.publisher}</dd>
      <dt>扩展标识</dt><dd>{manifest.extensionId}</dd>
      <dt>版本</dt><dd>{manifest.version}</dd>
      <dt>声明协议</dt><dd>{manifest.contractVersion}</dd>
      <dt>适用 VSS 版本</dt><dd>{manifest.hostRequirement}</dd>
      <dt>操作</dt><dd>{describeAction(manifest)}</dd>
      <dt>权限</dt><dd>读取当前已保存的单个章节</dd>
    </dl>
    {manifest.description && <p className="ext-description">{manifest.description}</p>}
    {manifest.action.kind === 'review'
      ? <details><summary>审校规则（{manifest.action.rules.length}）</summary>
        <ul>{manifest.action.rules.map(rule => <li key={rule.id}>
          {rule.label} · {describeRule(rule)}
        </li>)}</ul>
      </details>
      : <dl className="ext-details">
        <dt>章节标题</dt><dd>{{none: '不附加', plain: '纯文本', markdown: 'Markdown'}[manifest.action.heading]}</dd>
        <dt>换行符</dt><dd>{manifest.action.normalizeLineEndings ? '统一为 LF' : '保留原样'}</dd>
      </dl>}
  </>
}

export function ExtensionsWorkspace({
  projectId, documentId, chapterId, documentRevision, onClose, onDirtyChange,onLocate,
}: ExtensionsWorkspaceProps) {
  const [catalog, setCatalog] = useState<Catalog>()
  const [selectedId, setSelectedId] = useState<string>()
  const [confirmation, setConfirmation] = useState<Confirmation>()
  const [consent, setConsent] = useState(false)
  const [preview, setPreview] = useState<Preview>()
  const [busy, setBusy] = useState(false)
  const locked = useRef(false)
  const locating = useRef(false)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const active = useRef(false)
  const contextGeneration = useRef(0)
  const choice = useRef<Selection | undefined>(undefined)
  const operation = useRef<{key: string; commandId: string} | undefined>(undefined)
  const context: ChapterContext | undefined = projectId && documentId && chapterId &&
    typeof documentRevision === 'number' && Number.isSafeInteger(documentRevision) && documentRevision >= 0
    ? {projectId, documentId, chapterId, documentRevision} : undefined
  const dirty = busy || Boolean(confirmation)

  useLayoutEffect(() => {
    contextGeneration.current++
    setPreview(undefined)
  }, [projectId, documentId, chapterId, documentRevision])

  useEffect(() => {
    active.current = true
    return () => {
      active.current = false
      if (choice.current) void extensions.release(choice.current.selection).catch(() => {})
    }
  }, [])
  useEffect(() => {
    // Read-only navigation hands dismissal to the host. Its busy render must
    // not re-lock that handoff after onDirtyChange(false); unmounting still
    // invalidates every in-flight confirmation through active/generation.
    onDirtyChange?.(dirty && !locating.current)
  }, [dirty, onDirtyChange])
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange])

  async function perform(action: () => Promise<void>) {
    if (locked.current) return
    locked.current = true
    setBusy(true)
    setMessage('')
    setError('')
    try {
      await action()
    } catch (cause) {
      if (active.current) setError(extensionError(cause))
    } finally {
      locked.current = false
      if (active.current) setBusy(false)
    }
  }

  function refresh() {
    return perform(async () => {
      const fresh = await extensions.list()
      if (active.current) {
        setCatalog(fresh)
        setPreview(undefined)
      }
    })
  }

  useEffect(() => { void refresh() }, [])

  function identity(entry: InstalledExtension) {
    return {extensionId: entry.manifest.extensionId, manifestSha256: entry.manifestSha256}
  }

  function commandId(payload: unknown) {
    const key = JSON.stringify(payload)
    if (operation.current?.key !== key) operation.current = {key, commandId: crypto.randomUUID()}
    return operation.current.commandId
  }

  function showConfirmation(next: Confirmation) {
    setConsent(false)
    setConfirmation(next)
  }

  function choose() {
    void perform(async () => {
      const selected = await extensions.inspect()
      if (!selected) return
      if (!active.current) {
        await extensions.release(selected.selection)
        return
      }
      choice.current = selected
      showConfirmation({kind: 'install', choice: selected})
    })
  }

  function dismiss() {
    if (locked.current) return
    if (choice.current) void extensions.release(choice.current.selection).catch(() => {})
    choice.current = undefined
    operation.current = undefined
    setConfirmation(undefined)
    setConsent(false)
    setError('')
  }

  function confirm() {
    if (!catalog || !confirmation || (confirmation.kind === 'enable' && !consent)) return
    const {revision} = catalog
    void perform(async () => {
      let updated: Catalog
      if (confirmation.kind === 'install') {
        const selected = confirmation.choice
        updated = await extensions.install(selected, revision, commandId([revision, selected.selection]))
        choice.current = undefined
        void extensions.release(selected.selection).catch(() => {})
        if (active.current) {
          setSelectedId(selected.manifest.extensionId)
          setMessage('已安装。启用时需要确认读取权限。')
        }
      } else {
        const target = identity(confirmation.entry)
        const edit = confirmation.kind === 'enable'
          ? {kind: 'setEnabled' as const, ...target, enabled: true, approvedCapabilities: confirmation.entry.manifest.capabilities}
          : {kind: 'remove' as const, ...target}
        updated = await extensions.change(edit, revision, commandId([revision, edit]))
        if (active.current) setMessage(confirmation.kind === 'enable' ? '已启用扩展。' : '已移除扩展。')
      }
      operation.current = undefined
      if (active.current) {
        setCatalog(updated)
        setPreview(undefined)
        setConfirmation(undefined)
        setConsent(false)
      }
    })
  }

  function disable(entry: InstalledExtension) {
    if (!catalog) return
    const edit = {kind: 'setEnabled' as const, ...identity(entry), enabled: false, approvedCapabilities: []}
    const {revision} = catalog
    void perform(async () => {
      const fresh = await extensions.change(edit, revision, commandId([revision, edit]))
      operation.current = undefined
      if (active.current) {
        setCatalog(fresh)
        setPreview(undefined)
        setMessage('已停用扩展。')
      }
    })
  }

  function run(entry: InstalledExtension) {
    if (!context || !catalog || !entry.enabled) return
    void perform(async () => {
      setPreview(undefined)
      const generation = contextGeneration.current
      const result = await extensions.preview(context, entry, catalog.revision)
      if (generation !== contextGeneration.current) return
      if (result.projectId !== context.projectId || result.documentId !== context.documentId ||
        result.chapterId !== context.chapterId || result.documentRevision !== context.documentRevision ||
        result.extensionId !== entry.manifest.extensionId || result.manifestSha256 !== entry.manifestSha256) {
        throw new Error('EXTENSION_DOCUMENT_CHANGED')
      }
      if (active.current) setPreview(result)
    })
  }

  function locateFinding(finding:Finding){
    if(confirmation||locked.current||!context||!catalog||!current||!result||!onLocate)return
    const original=result,entry=current,revision=catalog.revision,scope=context,generation=contextGeneration.current
    locating.current=true
    void perform(async()=>{
      const check=async()=>{const fresh=await extensions.preview(scope,entry,revision);if(!active.current||generation!==contextGeneration.current)throw Error('EXTENSION_DOCUMENT_CHANGED');return checkedLocation(fresh,original,finding,scope,entry)}
      // Construct the request from the displayed evidence without reading the
      // chapter. The host owns the save/IME gate and invokes check only after
      // that boundary, then rechecks before installing the exact selection.
      const target=checkedLocation(original,original,finding,scope,entry)
      onDirtyChange?.(false);await onLocate(target,check)
    }).finally(()=>{locating.current=false})
  }

  const current = catalog?.entries.find(entry => entry.manifest.extensionId === selectedId) ?? catalog?.entries[0]
  const result = preview && context && current?.enabled &&
    preview.projectId === context.projectId && preview.documentId === context.documentId &&
    preview.chapterId === context.chapterId && preview.documentRevision === context.documentRevision &&
    preview.extensionId === current.manifest.extensionId && preview.manifestSha256 === current.manifestSha256
    ? preview : undefined
  const candidate = confirmation
    ? confirmation.kind === 'install' ? confirmation.choice.manifest : confirmation.entry.manifest
    : undefined

  function exportResult() {
    if (!result || result.output.kind !== 'formatted') return
    const {text} = result.output
    void perform(async () => {
      const destination = await native.export(`${result.chapterTitle}（扩展预览）`, text)
      if (active.current && destination) setMessage('已另存 TXT。')
    })
  }

  return <section className="ext-workspace" aria-label="扩展管理">
    <header className="ext-header">
      <h2>扩展</h2>
      <div className="ext-actions">
        <button disabled={!catalog || busy || Boolean(confirmation)} onClick={choose}>选择扩展声明</button>
        <button disabled={busy} onClick={() => void refresh()}>刷新列表</button>
        <button disabled={dirty} onClick={onClose}>关闭</button>
      </div>
    </header>
    {error && <p className="ext-message ext-error" role="alert">{error}</p>}
    {message && <p className="ext-message" role="status">{message}</p>}
    {confirmation && candidate && <section className="ext-confirm" aria-labelledby="ext-confirm-title">
      <h3 id="ext-confirm-title">
        {confirmation.kind === 'install' ? '安装扩展' : confirmation.kind === 'enable' ? '确认扩展权限' : '移除扩展'}
      </h3>
      <p><strong>{candidate.name}</strong>{confirmation.kind === 'install' && ` · ${confirmation.choice.fileName}`}</p>
      {confirmation.kind !== 'remove' && <Details manifest={candidate}/>}
      {confirmation.kind === 'enable' && <label className="ext-consent">
        <input type="checkbox" checked={consent} disabled={busy} onChange={event => setConsent(event.target.checked)}/>
        允许此版本读取当前已保存的单个章节
      </label>}
      <div className="ext-actions">
        <button disabled={busy || (confirmation.kind === 'enable' && !consent)} onClick={confirm}>
          {confirmation.kind === 'install' ? '确认安装' : confirmation.kind === 'enable' ? '授权并启用' : '确认移除'}
        </button>
        <button disabled={busy} onClick={dismiss}>取消</button>
      </div>
    </section>}
    {!catalog && !error && <p className="ext-message" role="status">正在读取已安装扩展…</p>}
    {catalog && <div className="ext-grid">
      <nav className="ext-list" aria-label="已安装扩展">
        <h3>已安装</h3>
        {catalog.entries.length === 0 && <p>暂无扩展。可选择本地声明文件安装。</p>}
        {catalog.entries.map(entry => <button key={entry.manifest.extensionId} type="button"
          aria-pressed={entry.manifest.extensionId === current?.manifest.extensionId}
          disabled={busy || Boolean(confirmation)} onClick={() => {
            setSelectedId(entry.manifest.extensionId)
            setPreview(undefined)
          }}>
          <strong>{entry.manifest.name}</strong>
          <small>{entry.manifest.version} · {entry.compatible ? entry.enabled ? '已启用' : '已停用' : '版本不兼容'}</small>
        </button>)}
      </nav>
      {current && <section className="ext-detail" aria-labelledby="ext-selected-title">
        <h3 id="ext-selected-title">{current.manifest.name}</h3>
        <Details manifest={current.manifest}/>
        <div className="ext-actions">
          {current.enabled
            ? <button disabled={dirty} onClick={() => disable(current)}>停用</button>
            : <button disabled={dirty || !current.compatible} onClick={() => showConfirmation({kind: 'enable', entry: current})}>启用</button>}
          <button disabled={dirty} onClick={() => showConfirmation({kind: 'remove', entry: current})}>移除</button>
          <button disabled={dirty || !context || !current.enabled} onClick={() => run(current)}>运行预览</button>
        </div>
        {!context && <p className="ext-description">打开并保存正文中的章节后可运行扩展。</p>}
        {result && <section className="ext-result" aria-labelledby="ext-result-title">
          <h4 id="ext-result-title">预览 · {result.chapterTitle}</h4>
          <p className="ext-description">正文保存版本 {result.documentRevision}</p>
          {result.output.kind === 'review' ? <>
            {result.output.findings.length === 0 && <p>没有匹配到审校规则。</p>}
            <ol>{result.output.findings.map((finding, index) => <li
              key={finding.id??`${finding.ruleId}:${finding.line}:${finding.column}:${index}`} data-extension-finding={finding.id}>
              <strong>{finding.severity === 'warning' ? '警告' : '建议'} · {finding.label}</strong>
              <small>第 {finding.line} 行，第 {finding.column} 字</small>
              <code>{finding.excerpt}</code>
              {finding.message&&<p>{finding.message}</p>}{finding.suggestion&&<p>作者设置的建议写法：<strong>{finding.suggestion}</strong>（不会自动替换）</p>}
              {onLocate&&<button disabled={busy||!!confirmation} onClick={()=>locateFinding(finding)}>定位到正文</button>}
            </li>)}</ol>
            {result.output.truncated && <p>结果或规则检查达到限额，当前只展示可核对的部分；可缩小规则范围后再审阅。</p>}
          </> : <>
            <textarea aria-label="格式化文本预览" readOnly value={result.output.text}/>
            <div className="ext-actions"><button disabled={busy} onClick={exportResult}>另存预览 TXT</button></div>
          </>}
        </section>}
      </section>}
    </div>}
  </section>
}
