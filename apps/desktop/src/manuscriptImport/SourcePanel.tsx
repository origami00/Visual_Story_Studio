import { useMemo, useRef } from 'react'
import { Icon } from '../Icons'
import { applyEditorChange, editorText, pasteEditorText } from '../lineEndings'
import { byteLimit, type Format } from './model'

interface Props {
  text: string
  format: Format
  reading: boolean
  choose: () => void
  change: (text: string) => void
  setFormat: (format: Format) => void
  warn: (message: string) => void
}

export function size(bytes: number) {
  return bytes < 1024 ? bytes + ' 字节' :
    bytes < 1024 * 1024 ? (bytes / 1024).toFixed(1) + ' KiB' : (bytes / (1024 * 1024)).toFixed(2) + ' MiB'
}

export function SourcePanel({text,format,reading,choose,change,setFormat,warn}: Props) {
  const pasted = useRef<string | undefined>(undefined)
  const value = useMemo(() => editorText(text), [text])
  const bytes = useMemo(() => text.length > byteLimit ? undefined : new TextEncoder().encode(text).length, [text])
  return <section className="mi-source" aria-label="选择稿件">
    <div className="mi-file">
      <Icon name="folderOpen" size={28}/>
      <div>
        <strong>从本机导入 TXT 或 Markdown</strong>
        <p>支持 UTF-8、带 BOM 的 UTF-16。文件和解码后的正文均不超过 8 MiB。</p>
      </div>
      <button type="button" className="subtle" data-picker disabled={reading} onClick={choose}>
        {reading ? '正在读取…' : '选择文件'}
      </button>
    </div>
    <div className="mi-format">
      <strong>或粘贴正文</strong>
      <label>稿件格式
        <select aria-label="稿件格式" value={format} disabled={reading}
          onChange={e=>setFormat(e.target.value as Format)}>
          <option value="txt">纯文本</option>
          <option value="md">Markdown</option>
        </select>
      </label>
    </div>
    <textarea className="scroll" aria-label="粘贴正文" value={value} disabled={reading}
      placeholder={'第一章  初见\n　　在这里粘贴正文，下一步可以核对目录和每一章的内容。'}
      spellCheck={false} autoComplete="off" autoCorrect="off" onPaste={e => {
        pasted.current = undefined
        const incoming = e.clipboardData.getData('text/plain')
        if (!incoming) return
        const area = e.currentTarget
        const next = pasteEditorText(text,area.selectionStart,area.selectionEnd,incoming)
        if (next.length > byteLimit || new TextEncoder().encode(next).length > byteLimit) {
          e.preventDefault()
          warn('粘贴内容超过 8 MiB，未替换原有内容。请分批导入。')
          return
        }
        if (editorText(next) === value) {
          // React will not fire onChange for a line-ending-only paste.
          change(next)
        } else pasted.current = next
      }}
      onChange={e => {
        const raw = pasted.current
        pasted.current = undefined
        const next = e.target.value
        change(raw && editorText(raw) === next ? raw : applyEditorChange(text,next))
      }}/>
    <div className="mi-notes">
      <span>每次创建一部新作品，原文件保持不变。最多可导入 2,000 章。</span>
      <span>{bytes === undefined ? '超过 8 MiB' : size(bytes)}</span>
    </div>
  </section>
}
