// The caller must validate chapter identity, mounted text, and boundaries first.
export function revealOffsets(area: HTMLTextAreaElement, offset: number, end = offset) {
  area.setSelectionRange(offset, end, end === offset ? 'none' : 'backward')
  scrollToOffset(area, offset)
  area.dispatchEvent(new Event('select', { bubbles: true }))
}

function scrollToOffset(area: HTMLTextAreaElement, offset: number) {
  const mirror = area.parentElement?.querySelector<HTMLElement>('.prose.mirror')
  if (!mirror) return
  // A trailing zero-width character gives the final empty line a measurable
  // box. Leave the manuscript mirror available for search and layout changes.
  const ruler = mirror.cloneNode(false) as HTMLElement
  ruler.style.width = area.clientWidth + 'px'
  const text = document.createTextNode(area.value + '\u200b')
  ruler.append(text)
  mirror.after(ruler)
  try {
    const range = document.createRange()
    range.setStart(text, offset)
    range.setEnd(text, offset + (text.data.codePointAt(offset)! > 0xffff ? 2 : 1))
    const top = range.getBoundingClientRect().top - ruler.getBoundingClientRect().top
    area.scrollTop = Math.max(0, top - area.clientHeight * .35)
  } finally { ruler.remove() }
}
