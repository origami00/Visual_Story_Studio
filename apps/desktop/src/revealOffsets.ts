// The caller must validate chapter identity, mounted text, and boundaries first.
export function revealOffsets(area: HTMLTextAreaElement, offset: number, end = offset) {
  area.setSelectionRange(offset, end, end === offset ? 'none' : 'backward')
  scrollToOffset(area, offset)
  area.dispatchEvent(new Event('select', { bubbles: true }))
}

function scrollToOffset(area: HTMLTextAreaElement, offset: number) {
  if (offset === 0) {
    area.scrollTop = 0
    return
  }
  const mirror = area.parentElement?.querySelector<HTMLElement>('.prose.mirror')
  if (!mirror) return
  // A trailing zero-width character gives the final empty line a measurable
  // box. Leave the manuscript mirror available for search and layout changes.
  const ruler = mirror.cloneNode(false) as HTMLElement
  ruler.style.width = area.clientWidth + 'px'
  const value = area.value
  mirror.after(ruler)
  try {
    // Wrapping restarts at a hard line break. When the entire suffix,
    // including bottom padding, fits below the 35% anchor, the scroll
    // position must clamp to the bottom. Avoid laying out a huge chapter
    // twice just to reveal its last sentence.
    if (value.length > 16_384 && value.length - offset <= 4096) {
      const start = value.lastIndexOf('\n', offset - 1) + 1
      if (start > 0 && value.length - start <= 4096) {
        ruler.textContent = value.slice(start) + '\u200b'
        if (ruler.getBoundingClientRect().height <= area.clientHeight * .65) {
          area.scrollTop = area.scrollHeight
          return
        }
      }
    }
    const text = document.createTextNode(value + '\u200b')
    ruler.replaceChildren(text)
    const range = document.createRange()
    range.setStart(text, offset)
    range.setEnd(text, offset + (text.data.codePointAt(offset)! > 0xffff ? 2 : 1))
    const top = range.getBoundingClientRect().top - ruler.getBoundingClientRect().top
    area.scrollTop = Math.max(0, top - area.clientHeight * .35)
  } finally { ruler.remove() }
}
