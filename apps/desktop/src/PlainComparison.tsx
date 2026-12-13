import {useLayoutEffect, useMemo, useState} from 'react'
import './plain-comparison.css'
import {plainBoundaries} from './plainPages'

export type CompareProps = {left: string; right: string; leftLabel: string; rightLabel: string}

function PlainSide({text, label}: {text: string; label: string}) {
  const pages = useMemo(() => plainBoundaries(text), [text])
  const [index, turn] = useState(0)
  useLayoutEffect(() => {turn(0)}, [text])
  const count = pages.length - 1
  return <section aria-label={label} className="hc-original">
    <header><strong>{label}</strong>
      {count > 1 && <div>
        <button type="button" aria-label={label+'上一页'} disabled={!index}
          onClick={() => turn(index-1)}>上一页</button>
        <span aria-live="polite">{index+1} / {count}</span>
        <button type="button" aria-label={label+'下一页'} disabled={index+1===count}
          onClick={() => turn(index+1)}>下一页</button>
      </div>}
    </header>
    {text ? <pre key={index} tabIndex={0} aria-label={label+'原文'}>{text.slice(pages[index],pages[index+1])}</pre> :
      <p>此版本没有正文。</p>}
  </section>
}

export function PlainComparison({left,right,leftLabel,rightLabel,reason,retry}: CompareProps & {reason:string;retry?:()=>void}) {
  return <div className="hc-originals">
    <div role="alert">{reason} 下方逐页展示原文，未标记差异。
      {retry && <button type="button" onClick={retry}>重新比较</button>}
    </div>
    <div><PlainSide text={left} label={leftLabel}/><PlainSide text={right} label={rightLabel}/></div>
  </div>
}
