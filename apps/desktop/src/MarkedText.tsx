const symbols: Record<string, string> = {
  '\r\n': 'CRLF', '\n': 'LF', '\r': 'CR', '\t': 'Tab', ' ': '·', '　': '全角空格',
  '\u00a0': '不换行空格', '\u200b': '零宽空格', '\ufeff': 'BOM',
}

export function codePoints(text: string) {
  return Array.from(text, ch => 'U+' + ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')).join(' ')
}

// Show whitespace without substituting another character in the copied text.
export function MarkedText({ text }: { text: string }) {
  return text.split(/(\r\n|[\r\n\t \u3000\u00a0\u200b\ufeff])/u).map((piece, i) =>
    Object.hasOwn(symbols, piece) ? <span key={i} className="compare-space"
      data-symbol={symbols[piece]} aria-label={piece === ' ' ? '空格' : symbols[piece]}>{piece}</span> : piece)
}
