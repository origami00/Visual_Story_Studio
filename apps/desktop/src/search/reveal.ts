// A native textarea selection does not necessarily scroll into view on focus.
// Measure the prefix through the end of its paragraph so wrapped lines keep
// their original breaks. Never insert text or change the control's undo stack.
export function revealTextarea(area: HTMLTextAreaElement) {
  if (!area.clientWidth || area.scrollHeight <= area.clientHeight) return
  const start = area.selectionStart
  const value = area.value
  const newline = value.indexOf('\n', start + 1)
  const ruler = document.createElement('div')
  ruler.setAttribute('aria-hidden', 'true')
  const style = getComputedStyle(area)
  for (const property of [
    'font-family', 'font-size', 'font-weight', 'font-style', 'font-variant', 'font-stretch',
    'line-height', 'letter-spacing', 'word-spacing', 'text-indent', 'text-transform', 'tab-size',
    'white-space', 'word-break', 'overflow-wrap', 'line-break', 'direction',
    'padding-top', 'padding-right', 'padding-left',
  ]) ruler.style.setProperty(property, style.getPropertyValue(property))
  Object.assign(ruler.style, {
    position: 'fixed', visibility: 'hidden', pointerEvents: 'none', top: '0', left: '0',
    boxSizing: 'border-box', width: area.clientWidth + 'px',
  })
  const text = document.createTextNode(newline < 0 ? value : value.slice(0, newline))
  ruler.append(text)
  document.body.append(ruler)
  try {
    const range = document.createRange()
    range.setStart(text, start)
    range.setEnd(text, start + (value.codePointAt(start)! > 0xffff ? 2 : 1))
    const top = range.getBoundingClientRect().top - ruler.getBoundingClientRect().top
    area.scrollTop = Math.max(0, top - area.clientHeight * .3)
  } finally { ruler.remove() }
}

// Both a quotation and its enclosing detail pane may scroll independently.
// Centering the paragraph itself can leave the selected line off screen.
export function revealRange(element: HTMLElement, range: Range) {
  for (let box: HTMLElement | null = element; box && box !== document.body; box = box.parentElement) {
    if (box.scrollHeight <= box.clientHeight || !['auto', 'scroll'].includes(getComputedStyle(box).overflowY)) continue
    const first = range.getClientRects()[0]
    if (!first) return
    const top = first.top - box.getBoundingClientRect().top - box.clientTop
    if (top < 0 || top + first.height > box.clientHeight) box.scrollTop += top - box.clientHeight * .3
  }
}
