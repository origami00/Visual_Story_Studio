import { useId } from 'react'
import type { ExportFormat, ExportOptions } from './exportApi'
import './export-settings.css'

export function ExportSettings({ options, onChange: change, onVerbatim }: {
  options: ExportOptions
  onChange: (patch: Partial<ExportOptions>) => void
  onVerbatim: (checked: boolean) => void
}) {
  const noteId = useId()
  const exact = options.separation === 'verbatim'
  function setFormat(format: ExportFormat) {
    change({
      format, bom: format === 'txt' && options.bom,
      lineEnding: format === 'txt' || format === 'markdown' ? options.lineEnding : 'original',
    })
  }
  function checkbox(field: 'split' | 'includeWork' | 'includeChapter' | 'indent' | 'bom', label: string) {
    return <label className="export-settings-check" data-option={field}>
      <input type="checkbox" checked={options[field]} disabled={exact}
        onChange={e => change({ [field]: e.target.checked })} />
      {label}
    </label>
  }
  return <>
    <div className="export-mode">
      <h3>文件设置</h3>
      {options.format === 'txt' && <label>
        <input type="checkbox" checked={exact} aria-describedby={noteId}
          onChange={e => onVerbatim(e.target.checked)} />
        原样拼接正文
      </label>}
    </div>
    {options.format === 'txt' && <p id={noteId} className="export-mode-hint">
      {exact ? '仅本次生效。按所选顺序合成一个 TXT，保留正文中的换行和缩进，章间不加字符。取消勾选可恢复文件设置。'
        : '原样拼接只输出已保存的正文，适合把拆分的长章接回去。'}
    </p>}
    <div className="export-settings">
      <label className="export-settings-field">导出格式
        <select disabled={exact} value={options.format} onChange={e => setFormat(e.target.value as ExportFormat)}>
          <option value="txt">纯文本（UTF-8 TXT）</option><option value="markdown">Markdown（.md）</option>
          <option value="docx">Word 文档（.docx）</option><option value="html">HTML 阅读稿</option>
          <option value="epub">EPUB 电子书</option><option value="pdf">PDF 打印稿（A4）</option>
        </select>
      </label>
      <label className="export-settings-field">文件名
        <input type="text" maxLength={200} placeholder="留空自动命名" value={options.fileStem}
          onChange={e => change({ fileStem: e.target.value })} />
      </label>
      {checkbox('split', '每章单独成文件')}
      <fieldset className="export-settings-titles"><legend>输出标题</legend>
        {checkbox('includeWork', '作品名')}{checkbox('includeChapter', '章节名')}
      </fieldset>
      <label className="export-settings-field export-separation">章节分隔
        <select disabled={options.split || exact} value={options.separation}
          onChange={e => change({ separation: e.target.value as ExportOptions['separation'] })}>
          {exact && <option value="verbatim">不加任何字符</option>}
          <option value="none">仅换行</option><option value="blank">空一行</option>
          <option value="rule">分隔线</option><option value="page">分页符</option>
        </select>
      </label>
      {checkbox('indent', '补齐首行缩进')}
      {!exact && <p className="export-settings-note">{options.indent
        ? '保留空行。无缩进的非空行补两个全角空格，已有缩进保持原样。'
        : '保留正文空行和原有缩进。'}</p>}
      {(options.format === 'txt' || options.format === 'markdown') &&
        <label className="export-settings-field export-newlines">正文换行符
          <select disabled={exact} value={options.lineEnding} onChange={e => change({ lineEnding: e.target.value as ExportOptions['lineEnding'] })}>
            <option value="original">保留原样</option><option value="lf">LF</option><option value="crlf">CRLF（Windows）</option>
          </select>
        </label>}
      {options.format === 'txt' && checkbox('bom', '写入 UTF-8 BOM')}
    </div>
  </>
}
