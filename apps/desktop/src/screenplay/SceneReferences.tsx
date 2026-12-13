import { Icon } from '../Icons'
import type { Element } from './model'
import { referenceGroups, type ScriptReferences } from './references'
import type { ScriptSnapshot } from './session'

interface Props {
  source: ScriptSnapshot
  revision: number
  line: Element
  references: ScriptReferences
  blocked: boolean
}

export function SceneReferences({ source, revision, line, references, blocked }: Props) {
  const groups = referenceGroups({ ...source, revision }, line, references)
  if (!groups) return <p className="sp-reference-note">当前场景的关联需要重新读取。</p>
  if (!groups.length) return null
  return <section className="sp-references" aria-label="关联场景与章节">
    <strong>故事骨架与小说</strong>
    {blocked && <p>请先确认剧本已保存，再查看关联。</p>}
    {groups.map(({ node, chapters }) => <div key={node.target.documentNodeLinkId}>
      <button type="button" disabled={blocked} title={node.label}
        onClick={() => references.inspect(node.target)}><Icon name="outline"/><span>{node.label}</span></button>
      {chapters.map(({ label, target }, i) =>
        <button type="button" key={target?.chapter?.linkId ?? i} title={label}
          disabled={blocked || !target} onClick={() => { if (target) references.inspect(target) }}>
          <Icon name="book" size={13}/><span>{label}</span>
        </button>)}
    </div>)}
  </section>
}
