import type { ExportFormat, ExportOptions } from './exportApi'
import './export-settings.css'

export function ExportSettings({ options, onChange }: {
  options: ExportOptions
  onChange: (options: ExportOptions) => void
}) {
  function change(patch: Partial<ExportOptions>) { onChange({ ...options, ...patch }) }
  function setFormat(format: ExportFormat) {
    change({
      format, bom: format === 'txt' && options.bom,
      lineEnding: format === 'txt' || format === 'markdown' ? options.lineEnding : 'original',
    })
  }
  function checkbox(field: 'split' | 'includeWork' | 'includeChapter' | 'indent' | 'bom', label: string) {
    return <label className="export-settings-check" data-option={field}>
      <input type="checkbox" checked={options[field]} onChange={e => change({ [field]: e.target.checked })} />
      {label}
    </label>
  }
  return <div className="export-settings">
    <label className="export-settings-field">导出格式
      <select value={options.format} onChange={e => setFormat(e.target.value as ExportFormat)}>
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
      <select disabled={options.split} value={options.separation}
        onChange={e => change({ separation: e.target.value as ExportOptions['separation'] })}>
        <option value="none">仅换行</option><option value="blank">空一行</option>
        <option value="rule">分隔线</option><option value="page">分页符</option>
      </select>
    </label>
    {checkbox('indent', '补齐首行缩进')}
    <p className="export-settings-note">{options.indent
      ? '保留空行。无缩进的非空行补两个全角空格，已有缩进保持原样。'
      : '保留正文空行和原有缩进。'}</p>
    {(options.format === 'txt' || options.format === 'markdown') &&
      <label className="export-settings-field export-newlines">正文换行符
        <select value={options.lineEnding} onChange={e => change({ lineEnding: e.target.value as ExportOptions['lineEnding'] })}>
          <option value="original">保留原样</option><option value="lf">LF</option><option value="crlf">CRLF（Windows）</option>
        </select>
      </label>}
    {options.format === 'txt' && checkbox('bom', '写入 UTF-8 BOM')}
  </div>
}
