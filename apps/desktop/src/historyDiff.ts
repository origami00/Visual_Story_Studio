export type DiffPart = { text: string; changed: boolean };
export type DiffRow = {
  kind: 'equal' | 'insert' | 'delete' | 'change';
  left: DiffPart[];
  right: DiffPart[];
};
export type DiffResult = { rows: DiffRow[]; coarse: boolean };
export const HISTORY_PAGE_UNITS = 4096;

// Limits cover both computation and the eventual DOM. Input strings are never
// truncated: a budget exhaustion produces one lossless, coarse replacement.
const MAX_CODE_UNITS = 4 * 1024 * 1024;
const MAX_LINES = 12_000;
const MAX_ROWS = 2_000;
const MAX_PARTS = 6_000;
const MAX_LOCAL_CODE_UNITS = 16_000;
const MAX_GRAPHEMES = 2_048;
const MAX_LINE_CELLS = 120_000;
const MAX_LOCAL_CELLS = 180_000;
const MAX_TOTAL_LOCAL_CELLS = 800_000;
const MAX_SEGMENTED_CODE_UNITS = 256_000;
const MAX_LONG_SCAN_UNITS = 16 * 1024 * 1024;
const MAX_BOUNDARY_UNITS = 32 * 1024 * 1024;
const MAX_ANCHOR_SEARCH_UNITS = 8 * 1024 * 1024;
const MAX_BLOCK_ANCHORS = 32;
const MAX_BLOCK_DEPTH = 8;
const exhausted = Symbol('diff budget exhausted');
const segmenter = typeof Intl.Segmenter === 'function'
  ? new Intl.Segmenter(undefined, { granularity: 'grapheme' })
  : undefined;

function part(text: string, changed: boolean): DiffPart[] {
  return text ? [{ text, changed }] : [];
}

function whole(left: string, right: string, coarse: boolean): DiffResult {
  if (left === right) {
    return { rows: left ? [{ kind: 'equal', left: part(left, false), right: part(right, false) }] : [], coarse: false };
  }
  return {
    rows: [{ kind: !left ? 'insert' : !right ? 'delete' : 'change', left: part(left, true), right: part(right, true) }],
    coarse,
  };
}

function lines(text: string): string[] | undefined {
  const result: string[] = [];
  // Terminators belong to the preceding line. CRLF is one token and a final
  // terminator does not invent an extra empty string or discard an empty line.
  const matcher = /[^\r\n]*(?:\r\n|\r|\n|$)/g;
  for (let match = matcher.exec(text); match?.[0]; match = matcher.exec(text)) {
    if (result.length === MAX_LINES) return undefined;
    result.push(match[0]);
  }
  return result;
}

function graphemes(text: string): string[] | undefined {
  if (!segmenter) return undefined;
  const result: string[] = [];
  for (const item of segmenter.segment(text)) {
    if (result.length === MAX_GRAPHEMES) return undefined;
    result.push(item.segment);
  }
  return result;
}

function append(parts: DiffPart[], text: string, changed: boolean): void {
  if (!text) return;
  const previous = parts.at(-1);
  if (previous?.changed === changed) previous.text += text;
  else parts.push({ text, changed });
}

// Callers charge every cell before allocating. Uint16 is sufficient because all
// bounded LCS regions contain fewer than 65,536 tokens on either side.
function lcs(left: string[], right: string[], a: number, b: number, c: number, d: number): [number, number][] {
  const width = d - c + 1;
  const table = new Uint16Array((b - a + 1) * width);
  for (let i = b - a - 1; i >= 0; i--) {
    for (let j = d - c - 1; j >= 0; j--) {
      const index = i * width + j;
      table[index] = left[a + i] === right[c + j]
        ? table[index + width + 1] + 1
        : Math.max(table[index + width], table[index + 1]);
    }
  }
  const matches: [number, number][] = [];
  let i = 0;
  let j = 0;
  while (i < b - a && j < d - c) {
    if (left[a + i] === right[c + j]) matches.push([a + i++, c + j++]);
    else if (table[(i + 1) * width + j] >= table[i * width + j + 1]) i++;
    else j++;
  }
  return matches;
}

// Unique complete lines are stable anchors. Their longest increasing subsequence
// avoids quadratic work even when thousands of lines move or change at once.
function anchors(left: string[], right: string[], a: number, b: number, c: number, d: number): [number, number][] {
  const positions = (tokens: string[], start: number, end: number) => {
    const map = new Map<string, number>();
    for (let i = start; i < end; i++) map.set(tokens[i], map.has(tokens[i]) ? -1 : i);
    return map;
  };
  const leftPositions = positions(left, a, b);
  const rightPositions = positions(right, c, d);
  const candidates: [number, number][] = [];
  for (let i = a; i < b; i++) {
    const j = rightPositions.get(left[i]);
    if (leftPositions.get(left[i]) === i && j !== undefined && j >= 0) candidates.push([i, j]);
  }
  const tails: number[] = [];
  const previous = new Int32Array(candidates.length).fill(-1);
  for (let i = 0; i < candidates.length; i++) {
    let low = 0;
    let high = tails.length;
    while (low < high) {
      const middle = (low + high) >>> 1;
      if (candidates[tails[middle]][1] < candidates[i][1]) low = middle + 1;
      else high = middle;
    }
    if (low) previous[i] = tails[low - 1];
    tails[low] = i;
  }
  const result: [number, number][] = [];
  for (let index = tails.at(-1) ?? -1; index >= 0; index = previous[index]) result.push(candidates[index]);
  return result.reverse();
}

/** Lossless, bounded line-anchor diff with grapheme-level changes inside lines. */
export function diffText(left: string, right: string): DiffResult {
  if (left === right || !left || !right) return whole(left, right, false);
  if (left.length + right.length > MAX_CODE_UNITS) return whole(left, right, true);
  const leftLines = lines(left);
  const rightLines = lines(right);
  if (!leftLines || !rightLines) return whole(left, right, true);

  let coarse = false;
  let lineCells = MAX_LINE_CELLS;
  let localCells = MAX_TOTAL_LOCAL_CELLS;
  let segmentationUnits = MAX_SEGMENTED_CODE_UNITS;
  let scanUnits = MAX_LONG_SCAN_UNITS;
  let boundaryUnits = MAX_BOUNDARY_UNITS;
  let searchUnits = MAX_ANCHOR_SEARCH_UNITS;
  let blockAnchors = MAX_BLOCK_ANCHORS;
  let partCount = 0;
  const rows: DiffRow[] = [];

  const emit = (kind: DiffRow['kind'], leftParts: DiffPart[], rightParts: DiffPart[]) => {
    if (!leftParts.length && !rightParts.length) return;
    const previous = rows.at(-1);
    if (previous?.kind === kind) {
      const before = previous.left.length + previous.right.length;
      for (const item of leftParts) append(previous.left, item.text, item.changed);
      for (const item of rightParts) append(previous.right, item.text, item.changed);
      partCount += previous.left.length + previous.right.length - before;
    } else {
      rows.push({ kind, left: leftParts, right: rightParts });
      partCount += leftParts.length + rightParts.length;
    }
    if (rows.length > MAX_ROWS || partCount > MAX_PARTS) throw exhausted;
  };

  // Sparse changes in a giant paragraph must not require iterating all its
  // graphemes. Native random-access segmentation repairs the UTF-16 trim points.
  // Boundary queries are conservatively charged the entire queried string, so
  // even a single enormous combining/ZWJ/RI run cannot multiply unbounded work.
  const longChange = (oldLine: string, newLine: string, depth: number): void => {
    const fallback = () => {
      coarse = true;
      emit('change', part(oldLine, true), part(newLine, true));
    };
    if (!segmenter || depth > MAX_BLOCK_DEPTH || boundaryUnits < oldLine.length + newLine.length) return fallback();
    boundaryUnits -= oldLine.length + newLine.length;
    const bounds = (text: string) => {
      const segments = segmenter.segment(text);
      return (index: number, ceil: boolean): number | undefined => {
        if (index <= 0) return 0;
        if (index >= text.length) return text.length;
        if (boundaryUnits < text.length) return undefined;
        boundaryUnits -= text.length;
        const item = segments.containing(index);
        if (!item) return undefined;
        return ceil && item.index < index ? item.index + item.segment.length : item.index;
      };
    };
    const oldBound = bounds(oldLine);
    const newBound = bounds(newLine);
    let prefix = 0;
    while (prefix < oldLine.length && prefix < newLine.length && scanUnits > 0
      && oldLine.charCodeAt(prefix) === newLine.charCodeAt(prefix)) {
      prefix++;
      scanUnits--;
    }
    const oldPrefix = oldBound(prefix, false);
    const newPrefix = newBound(prefix, false);
    if (oldPrefix === undefined || newPrefix === undefined) return fallback();
    prefix = Math.min(oldPrefix, newPrefix);
    let suffix = 0;
    while (suffix < oldLine.length - prefix && suffix < newLine.length - prefix && scanUnits > 0
      && oldLine.charCodeAt(oldLine.length - suffix - 1) === newLine.charCodeAt(newLine.length - suffix - 1)) {
      suffix++;
      scanUnits--;
    }
    // RI pairing can give two identical suffixes different boundary parity.
    // Seek a common boundary a fixed number of times; otherwise keep no suffix.
    for (let attempt = 0; suffix > 0; attempt++) {
      const oldStart = oldBound(oldLine.length - suffix, true);
      const newStart = newBound(newLine.length - suffix, true);
      if (oldStart === undefined || newStart === undefined) return fallback();
      const safe = Math.min(oldLine.length - oldStart, newLine.length - newStart);
      if (safe === suffix) break;
      suffix = attempt < 3 ? safe : 0;
    }
    if (prefix) emit('equal', part(oldLine.slice(0, prefix), false), part(newLine.slice(0, prefix), false));
    const oldEnd = oldLine.length - suffix;
    const newEnd = newLine.length - suffix;
    const oldMiddle = oldLine.slice(prefix, oldEnd);
    const newMiddle = newLine.slice(prefix, newEnd);
    if (!oldMiddle || !newMiddle) {
      emit(!oldMiddle ? 'insert' : 'delete', part(oldMiddle, true), part(newMiddle, true));
    } else if (prefix || suffix) {
      change(oldMiddle, newMiddle, depth + 1);
    } else {
      let anchor: [number, number, number] | undefined;
      // Three bounded probes favor a nearby occurrence, avoiding arbitrary
      // first-occurrence alignment in repetitive Chinese prose. Every accepted
      // block begins and ends at a real grapheme boundary on both sides.
      if (depth < MAX_BLOCK_DEPTH && blockAnchors > 0 && scanUnits > 0) {
        for (const fraction of [0.5, 0.33, 0.67]) {
          if (searchUnits < newMiddle.length * 2) break;
          const start = oldBound(Math.floor(oldMiddle.length * fraction), true);
          if (start === undefined || start + 128 >= oldMiddle.length) continue;
          const end = oldBound(start + 128, false);
          if (end === undefined || end - start < 32) continue;
          const sample = oldMiddle.slice(start, end);
          searchUnits -= newMiddle.length * 2;
          const expected = Math.floor(start * newMiddle.length / oldMiddle.length);
          const following = newMiddle.indexOf(sample, expected);
          const preceding = newMiddle.lastIndexOf(sample, expected);
          const candidates = [...new Set([following, preceding])].filter(index => index >= 0)
            .sort((a, b) => Math.abs(a - expected) - Math.abs(b - expected));
          let bestCost = Infinity;
          const edgeCost = (a: string, b: string): number => {
            let start = 0;
            let end = 0;
            while (start < a.length && start < b.length && a.charCodeAt(start) === b.charCodeAt(start)) {
              if (scanUnits <= 0) return Infinity;
              scanUnits--;
              start++;
            }
            while (end < a.length - start && end < b.length - start
              && a.charCodeAt(a.length - end - 1) === b.charCodeAt(b.length - end - 1)) {
              if (scanUnits <= 0) return Infinity;
              scanUnits--;
              end++;
            }
            return a.length + b.length - 2 * (start + end);
          };
          for (const index of candidates) {
            if (newBound(index, false) === index && newBound(index + sample.length, false) === index + sample.length) {
              const cost = edgeCost(oldMiddle.slice(0, start), newMiddle.slice(0, index))
                + edgeCost(oldMiddle.slice(end), newMiddle.slice(index + sample.length));
              if (!anchor || cost < bestCost) {
                anchor = [start, index, sample.length];
                bestCost = cost;
              }
            }
          }
          if (anchor) break;
        }
      }
      if (anchor) {
        blockAnchors--;
        const [oldStart, newStart, length] = anchor;
        change(oldMiddle.slice(0, oldStart), newMiddle.slice(0, newStart), depth + 1);
        emit('equal', part(oldMiddle.slice(oldStart, oldStart + length), false), part(newMiddle.slice(newStart, newStart + length), false));
        change(oldMiddle.slice(oldStart + length), newMiddle.slice(newStart + length), depth + 1);
      } else {
        coarse = true;
        emit('change', part(oldMiddle, true), part(newMiddle, true));
      }
    }
    if (suffix) emit('equal', part(oldLine.slice(oldEnd), false), part(newLine.slice(newEnd), false));
  };

  const change = (oldLine: string, newLine: string, depth = 0): void => {
    if (oldLine === newLine) {
      emit('equal', part(oldLine, false), part(newLine, false));
      return;
    }
    const fallback = () => {
      coarse = true;
      emit('change', part(oldLine, true), part(newLine, true));
    };
    const units = oldLine.length + newLine.length;
    if (units > MAX_LOCAL_CODE_UNITS) return longChange(oldLine, newLine, depth);
    if (units > segmentationUnits || localCells <= 0) return fallback();
    segmentationUnits -= units;
    const oldTokens = graphemes(oldLine);
    const newTokens = graphemes(newLine);
    if (!oldTokens || !newTokens) return longChange(oldLine, newLine, depth);
    let prefix = 0;
    while (prefix < oldTokens.length && prefix < newTokens.length && oldTokens[prefix] === newTokens[prefix]) prefix++;
    let oldEnd = oldTokens.length;
    let newEnd = newTokens.length;
    while (oldEnd > prefix && newEnd > prefix && oldTokens[oldEnd - 1] === newTokens[newEnd - 1]) {
      oldEnd--;
      newEnd--;
    }
    const cells = (oldEnd - prefix + 1) * (newEnd - prefix + 1);
    if (cells > MAX_LOCAL_CELLS) return fallback();
    if (cells > localCells) {
      localCells = 0;
      return fallback();
    }
    localCells -= cells;
    const oldParts = part(oldTokens.slice(0, prefix).join(''), false);
    const newParts = part(newTokens.slice(0, prefix).join(''), false);
    let oldIndex = prefix;
    let newIndex = prefix;
    for (const [i, j] of lcs(oldTokens, newTokens, prefix, oldEnd, prefix, newEnd)) {
      append(oldParts, oldTokens.slice(oldIndex, i).join(''), true);
      append(newParts, newTokens.slice(newIndex, j).join(''), true);
      append(oldParts, oldTokens[i], false);
      append(newParts, newTokens[j], false);
      oldIndex = i + 1;
      newIndex = j + 1;
    }
    append(oldParts, oldTokens.slice(oldIndex, oldEnd).join(''), true);
    append(newParts, newTokens.slice(newIndex, newEnd).join(''), true);
    append(oldParts, oldTokens.slice(oldEnd).join(''), false);
    append(newParts, newTokens.slice(newEnd).join(''), false);
    emit('change', oldParts, newParts);
  };

  const paired = (a: number, b: number, c: number, d: number) => {
    // Measure how much padding line-by-line pairing would add to an
    // unmatched block. Even two paragraphs can strand pages of text.
    // Keep sparse edits and shared prefixes/suffixes via the bounded diff.
    if (a < b && c < d && (b - a > 1 || d - c > 1)) {
      let oldUnits = 0, newUnits = 0, pairedUnits = 0;
      for (let i = 0; a + i < b || c + i < d; i++) {
        const oldSize = a + i < b ? leftLines[a + i].length : 0;
        const newSize = c + i < d ? rightLines[c + i].length : 0;
        oldUnits += oldSize;
        newUnits += newSize;
        pairedUnits += Math.max(oldSize, newSize);
      }
      const padding = pairedUnits - Math.max(oldUnits, newUnits);
      if (Math.min(oldUnits, newUnits) >= HISTORY_PAGE_UNITS && padding >= HISTORY_PAGE_UNITS / 2) {
        change(leftLines.slice(a, b).join(''), rightLines.slice(c, d).join(''));
        return;
      }
    }
    while (a < b && c < d) change(leftLines[a++], rightLines[c++]);
    if (a < b) emit('delete', part(leftLines.slice(a, b).join(''), true), []);
    if (c < d) emit('insert', [], part(rightLines.slice(c, d).join(''), true));
  };

  const gap = (a: number, b: number, c: number, d: number) => {
    if (a === b || c === d) return paired(a, b, c, d);
    const cells = (b - a + 1) * (d - c + 1);
    if (cells > lineCells) {
      coarse = true;
      return paired(a, b, c, d);
    }
    lineCells -= cells;
    for (const [i, j] of lcs(leftLines, rightLines, a, b, c, d)) {
      paired(a, i, c, j);
      emit('equal', part(leftLines[i], false), part(rightLines[j], false));
      a = i + 1;
      c = j + 1;
    }
    paired(a, b, c, d);
  };

  try {
    let prefix = 0;
    while (prefix < leftLines.length && prefix < rightLines.length && leftLines[prefix] === rightLines[prefix]) prefix++;
    let leftEnd = leftLines.length;
    let rightEnd = rightLines.length;
    while (leftEnd > prefix && rightEnd > prefix && leftLines[leftEnd - 1] === rightLines[rightEnd - 1]) {
      leftEnd--;
      rightEnd--;
    }
    if (prefix) emit('equal', part(leftLines.slice(0, prefix).join(''), false), part(rightLines.slice(0, prefix).join(''), false));
    let a = prefix;
    let c = prefix;
    for (const [i, j] of anchors(leftLines, rightLines, prefix, leftEnd, prefix, rightEnd)) {
      gap(a, i, c, j);
      emit('equal', part(leftLines[i], false), part(rightLines[j], false));
      a = i + 1;
      c = j + 1;
    }
    gap(a, leftEnd, c, rightEnd);
    if (leftEnd < leftLines.length) {
      emit('equal', part(leftLines.slice(leftEnd).join(''), false), part(rightLines.slice(rightEnd).join(''), false));
    }
    return { rows, coarse };
  } catch (error) {
    if (error !== exhausted) throw error;
    return whole(left, right, true);
  }
}
