import { useEffect, useState, type CSSProperties } from 'react'
import { loadProse, proseChoices, saveProse, type FontFace, type ProsePreferences } from './proseStyle'
import './prose-style.css'

export function useProseStyle() {
  const [style, setStyle] = useState(loadProse)
  useEffect(() => saveProse(style), [style])
  return [style, setStyle] as const
}

const fonts = {
  sans: '"Microsoft YaHei UI", "Noto Sans SC", sans-serif',
  serif: '"Noto Serif SC", "SimSun", "Songti SC", serif',
  mono: '"Cascadia Mono", "Consolas", "Microsoft YaHei UI", monospace',
}

export function proseVariables(style: ProsePreferences): CSSProperties {
  return {
    '--prose-face': fonts[style.face],
    '--prose-read-size': style.readSize + 'px',
    '--prose-leading': style.lineHeight,
    '--prose-measure': style.width + 'px',
    '--prose-gap': style.paragraphGap + 'em',
    '--prose-indent': style.indent ? '2em' : '0',
  } as CSSProperties
}

export function ProseStyle({ style, onChange }: {
  style: ProsePreferences
  onChange: (value: ProsePreferences) => void
}) {
  const numberSelect = (key: keyof typeof proseChoices, label: string, unit: string) =>
    <label>{label}<select aria-label={label} value={style[key]}
      onChange={e => onChange({ ...style, [key]: Number(e.target.value) })}>
      {proseChoices[key].map(v => <option key={v} value={v}>{v}{unit}</option>)}
    </select></label>
  return <div className="display-fields prose-controls">
    <label>正文字体<select aria-label="正文字体" value={style.face}
      onChange={e => onChange({ ...style, face: e.target.value as FontFace })}>
      <option value="sans">黑体</option><option value="serif">宋体</option><option value="mono">等宽</option>
    </select></label>
    {numberSelect('lineHeight', '正文行距', ' 倍')}
    {numberSelect('width', '正文宽度', ' px')}
    {numberSelect('readSize', '阅读字号', ' px')}
    {numberSelect('paragraphGap', '阅读段距', ' 倍字高')}
    <label className="check"><input type="checkbox" checked={style.indent}
      onChange={e => onChange({ ...style, indent: e.target.checked })}/>阅读首行缩进两字</label>
  </div>
}
