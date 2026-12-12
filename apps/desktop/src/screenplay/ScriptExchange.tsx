import { useLayoutEffect, useRef, useState } from 'react'
import { parseFountain, toFountain } from './fountain'
import { sceneIndex } from './scenes'
import { headingText, kindLabels, type Elements, type NewKey } from './model'

export interface FountainFiles {
  // File selection, decoding, identity and no-overwrite checks belong to the host.
  read?: () => Promise<string | null>
  write?: (text: string) => Promise<boolean>
}

interface Props {
  mode: 'import' | 'export'
  lines: Elements
  files?: FountainFiles
  newKey: NewKey
  onAppend: (lines: Elements) => void
  onClose: () => void
  onBusy: (busy: boolean) => void
}

export function ScriptExchange({ mode, lines, files, newKey, onAppend, onClose, onBusy }: Props) {
  const importing = mode === 'import'
  const dialog = useRef<HTMLDialogElement>(null)
  const text = useRef<HTMLTextAreaElement>(null)
  const [output] = useState(() => importing ? { text: '', warnings: [] } : toFountain(lines))
  const [value, setValue] = useState(output.text)
  const [preview, setPreview] = useState<ReturnType<typeof parseFountain>>()
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  useLayoutEffect(() => {
    const el = dialog.current!
    el.showModal()
    if (!importing) text.current?.select()
    return () => el.close()
  }, [importing])

  function update(raw: string) {
    setValue(raw)
    setPreview(undefined)
    setNotice('')
  }
  function inspect() {
    if (!value.trim()) return
    try {
      const result = parseFountain(value, newKey)
      if (!result.lines.length) throw new Error()
      setPreview(result)
      setNotice('')
    } catch {
      setNotice('未识别出可追加的剧本内容，原稿保持不变。')
    }
  }
  async function fileAction() {
    if (busy) return
    setBusy(true)
    onBusy(true)
    try {
      if (importing && files?.read) {
        const raw = await files.read()
        if (raw !== null) update(raw)
      } else if (!importing && files?.write) {
        const written = await files.write(output.text)
        setNotice(written ? '已另存交换文件，项目保存状态不变。' : '已取消另存。')
      }
    } catch {
      setNotice(importing ? '未能读取文件。可粘贴剧本文字继续。' : '无法确认文件已写入，请核对目标位置。')
    } finally {
      setBusy(false)
      onBusy(false)
    }
  }
  const warnings = preview?.warnings || output.warnings
  return <dialog ref={dialog} aria-label={importing ? '导入 Fountain' : '导出 Fountain'} className="sp-exchange"
    onCancel={event => { event.preventDefault(); if (!busy) onClose() }}>
    <div className="sp-exchange-top">
      <strong>{importing ? '导入 Fountain' : '导出 Fountain'}</strong>
      <button type="button" disabled={busy} onClick={onClose}>关闭</button>
    </div>
    <p>{importing ? '粘贴剧本文字并预览。确认后只会追加到文末，不会覆盖原稿或按名字绑定人物。'
      : '可全选并复制到 .fountain 文件。交换文本不包含项目身份、人物 ID、引用关系或历史。'}</p>
    <textarea ref={text} aria-label="Fountain 文本" spellCheck={false} value={value}
      readOnly={!importing || busy} onChange={event => update(event.currentTarget.value)}
      placeholder={'INT. 候车厅 - 夜\n\n@林远\n（轻声）\n末班车还没走。'}/>
    {preview && <div className="sp-import-summary">
      <strong>{sceneIndex(preview.lines).filter(s => !s.preamble).length} 场 · {preview.lines.length} 段</strong>
      {preview.lines.slice(0, 4).map(line =>
        <p key={line.key}>{kindLabels[line.kind]}　{(line.kind === 'scene_heading' ? headingText(line) : line.text) || '空段落'}</p>)}
    </div>}
    {!!warnings.length && <ul>{warnings.map((warning, i) => <li key={i}>{warning}</li>)}</ul>}
    {notice && <p role="status">{notice}</p>}
    <div className="sp-exchange-actions">
      {importing && files?.read && <button type="button" disabled={busy} onClick={fileAction}>选择文件</button>}
      {!importing && <button type="button" onClick={() => { text.current?.focus(); text.current?.select() }}>全选文本</button>}
      {!importing && files?.write && <button type="button" className="sp-primary" disabled={busy || !value}
        onClick={fileAction}>另存新文件</button>}
      {importing && (preview
        ? <button type="button" className="sp-primary" disabled={busy}
          onClick={() => onAppend(preview.lines)}>追加到文末</button>
        : <button type="button" className="sp-primary" disabled={busy || !value.trim()}
          onClick={inspect}>预览导入</button>)}
    </div>
  </dialog>
}
