import { trimChapterTitle } from '../chapterLabels'
import { chapterRisk, safeChapterCuts } from './longChapter'
import { chapterLimit, importTitleError, type ImportChapter, type Part } from './split'

export function searchRisks(chapters: ImportChapter[]) {
  return chapters.flatMap(({text}, index) => {
    const risk = chapterRisk(text)
    return risk ? [{index, risk}] : []
  })
}
export type Risks = ReturnType<typeof searchRisks>

export function riskLabel(risks: Risks) {
  const which = '第 ' + risks.map(r => r.index + 1).join('、') + ' 章'
  return which + (risks.every(r => r.risk === 'over')
    ? '超出检索上限，项目搜索会跳过正文。'
    : '接近或超出检索上限，项目搜索可能跳过正文。')
}

export type Division = {
  parts: Part[]
  continuations: Map<number,{original: number; number: number}>
}
export const limitMessage = '拆分后将超过 2,000 章。请先并回其他章节，或保留原章。'
export const splitError = '暂时无法拆分。可以重试或保留原章。'

// Workers suggest cut positions only. Reconstruct from the reviewed source,
// never from replacement text. Keep the original key on each first segment.
export function divide(parts: Part[], names: ReadonlyMap<number,string>, risks: Risks, cuts: number[][]): Division {
  if (!Array.isArray(cuts) || cuts.length !== risks.length || !risks.length) throw Error(splitError)
  const proposed = new Map(risks.map(({index}, i) => [index, cuts[i]]))
  const rows: Part[] = []
  const continuations: Division['continuations'] = new Map()
  let key = -3 // -1 and -2 belong to whole-manuscript and preface rows.
  for (const [index, part] of parts.entries()) {
    if (!proposed.has(index)) { rows.push(part); continue }
    const sites = proposed.get(index)
    if (!sites || !safeChapterCuts(part.text,sites)) throw Error(splitError)
    if (parts.length + continuations.size + sites.length > chapterLimit) throw Error(limitMessage)
    const title = trimChapterTitle(names.get(part.key) ?? part.title)
    let start = 0
    for (const [i, end] of [...sites,part.text.length].entries()) {
      const text = part.text.slice(start,end)
      if (chapterRisk(text)) throw Error(splitError)
      const headingEnd = !i && part.headingEnd && part.headingEnd <= end ? part.headingEnd : undefined
      const empty = !/[^\p{White_Space}\ufeff]/u.test(text.slice(headingEnd ?? 0))
      if (i === 0) {
        rows.push({...part,text,empty,headingEnd})
      } else {
        const suffix = i === 1 ? '（续）' : '（续 ' + i + '）'
        const name = !title || importTitleError(title+suffix) ? '第 ' + (index+1) + ' 章' + suffix : title + suffix
        continuations.set(key,{original:part.key,number:index+1})
        rows.push({key:key--,line:part.line,title:name,text,empty,overlong:false})
      }
      start = end
    }
  }
  if (!continuations.size) throw Error(splitError)
  return {parts:rows, continuations}
}
