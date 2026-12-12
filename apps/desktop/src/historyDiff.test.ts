import { describe, expect, it, vi } from 'vitest';
import { diffText, type DiffResult } from './historyDiff';

function assertLossless(left: string, right: string, result = diffText(left, right)): DiffResult {
  expect(result.rows.flatMap(row => row.left).map(item => item.text).join('')).toBe(left);
  expect(result.rows.flatMap(row => row.right).map(item => item.text).join('')).toBe(right);
  expect(result.rows.length).toBeLessThanOrEqual(2_000);
  expect(result.rows.reduce((count, row) => count + row.left.length + row.right.length, 0)).toBeLessThanOrEqual(6_000);
  const unchanged = (side: 'left' | 'right') => result.rows.flatMap(row => row[side])
    .filter(item => !item.changed).map(item => item.text).join('');
  expect(unchanged('left')).toBe(unchanged('right'));
  for (const row of result.rows) {
    expect([...row.left, ...row.right].every(item => item.text.length > 0)).toBe(true);
    if (row.kind === 'equal') {
      expect(row.left.every(item => !item.changed)).toBe(true);
      expect(row.right.every(item => !item.changed)).toBe(true);
    }
    if (row.kind === 'insert') expect(row.left).toEqual([]);
    if (row.kind === 'delete') expect(row.right).toEqual([]);
  }
  return result;
}

function assertGraphemeBoundaries(left: string, right: string, result: DiffResult): void {
  const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
  for (const [side, text] of [['left', left], ['right', right]] as const) {
    const segments = segmenter.segment(text);
    let offset = 0;
    for (const item of result.rows.flatMap(row => row[side])) {
      if (offset < text.length) expect(segments.containing(offset)?.index).toBe(offset);
      offset += item.text.length;
    }
    expect(offset).toBe(text.length);
  }
}

describe('history text diff', () => {
  it('handles empty, identical, added and removed texts', () => {
    expect(assertLossless('', '')).toEqual({ rows: [], coarse: false });
    const same = '甲\r\n\r\n𠮷 e\u0301👨‍👩‍👧‍👦\r尾\n';
    expect(assertLossless(same, same).rows).toEqual([
      { kind: 'equal', left: [{ text: same, changed: false }], right: [{ text: same, changed: false }] },
    ]);
    expect(assertLossless('', same).rows[0].kind).toBe('insert');
    expect(assertLossless(same, '').rows[0].kind).toBe('delete');
  });

  it('highlights Chinese, punctuation and whitespace without normalizing them', () => {
    const result = assertLossless('他 说：“你好。”\t\n', '她说：“你好！” \n');
    expect(result.coarse).toBe(false);
    expect(result.rows[0].kind).toBe('change');
    expect(result.rows[0].left.filter(item => item.changed).map(item => item.text).join('')).toBe('他 。\t');
    expect(result.rows[0].right.filter(item => item.changed).map(item => item.text).join('')).toBe('她！ ');
  });

  it('preserves empty lines and makes CRLF, CR, LF and final terminators visible changes', () => {
    for (const [left, right] of [
      ['甲\r\n乙\r丙\n\n尾', '甲\n乙\r\n丙\r\n尾\n'],
      ['\r\n\r\n', '\n\n'], ['甲\n', '甲'], ['甲\n\n乙', '甲\n乙'],
      ['\r', '\n'], ['\n', '\r\n'], [' ', '\t'],
    ]) {
      const result = assertLossless(left, right);
      expect(result.rows.some(row => row.kind !== 'equal')).toBe(true);
      expect(result.rows.flatMap(row => [...row.left, ...row.right]).some(item => item.changed)).toBe(true);
    }
  });

  it('never divides supplementary characters, combining marks or extended ZWJ graphemes', () => {
    const before = ['𠮷', 'e\u0301', '👨‍👩‍👧‍👦', '👩🏽‍💻', '🇨🇳', '✌️', 'क्‍ष'];
    const after = ['𠮶', 'e\u0300', '👩‍👩‍👧‍👦', '👨🏽‍💻', '🇯🇵', '✌', 'क'];
    for (let i = 0; i < before.length; i++) {
      const result = assertLossless(`前${before[i]}后`, `前${after[i]}后`);
      expect(result.coarse).toBe(false);
      expect(result.rows[0].left.filter(item => item.changed)).toEqual([{ text: before[i], changed: true }]);
      expect(result.rows[0].right.filter(item => item.changed)).toEqual([{ text: after[i], changed: true }]);
    }
  });

  it('anchors unchanged lines around insertions, deletions and multiple local edits', () => {
    const left = '序章\n第一句。\n稳定锚点\r\n删除行\n第二句。\n尾声';
    const right = '序章\n插入行\n第一句！\n稳定锚点\r\n第二句？\n尾声';
    const result = assertLossless(left, right);
    expect(result.coarse).toBe(false);
    expect(result.rows.some(row => row.kind === 'equal' && row.left[0].text === '稳定锚点\r\n')).toBe(true);
    expect(result.rows.some(row => row.kind === 'change')).toBe(true);
    const insert = assertLossless('首\n尾', '首\n新增\n尾');
    expect(insert.rows.find(row => row.kind === 'insert')?.right).toEqual([{ text: '新增\n', changed: true }]);
    expect(assertLossless('首\n删除\n尾', '首\n尾').rows.some(row => row.kind === 'delete')).toBe(true);
  });

  it('finds repeated-line matches in bounded gaps and handles reordered unique anchors', () => {
    const repeated = assertLossless('甲\n甲\n甲\n尾', '甲\n乙\n甲\n甲\n尾');
    expect(repeated.coarse).toBe(false);
    expect(repeated.rows.some(row => row.kind === 'insert')).toBe(true);
    assertLossless('甲\n乙\n丙\n丁\n', '丙\n甲\n丁\n乙\n');
  });

  it('coalesces thousands of identical lines into one equal row', () => {
    const common = '相同\r\n'.repeat(10_000);
    const result = assertLossless(`${common}旧`, `${common}新`);
    expect(result.rows).toHaveLength(2);
    expect(result.rows[0].left).toEqual([{ text: common, changed: false }]);
  });

  it('bounds a giant paragraph without grapheme iteration and restores all text', () => {
    const left = '甲'.repeat(150_000) + '👩‍💻';
    const right = '乙'.repeat(150_000) + '👨‍💻';
    const result = assertLossless(left, right);
    expect(result.coarse).toBe(true);
    expect(result.rows).toHaveLength(1);
    expect(result.rows[0].left).toHaveLength(1);
  });

  it('precisely locates a single edit in a hundred-thousand-character paragraph', () => {
    const prefix = '甲'.repeat(50_000);
    const suffix = '乙'.repeat(50_000);
    for (const [oldText, newText] of [['旧', '新'], ['', '👩🏽‍💻'], ['e\u0301', ''], ['e\u0301', 'e\u0300']]) {
      const left = prefix + oldText + suffix;
      const right = prefix + newText + suffix;
      const result = assertLossless(left, right);
      expect(result.coarse).toBe(false);
      expect(result.rows.flatMap(row => row.left).filter(item => item.changed).map(item => item.text).join('')).toBe(oldText);
      expect(result.rows.flatMap(row => row.right).filter(item => item.changed).map(item => item.text).join('')).toBe(newText);
      assertGraphemeBoundaries(left, right, result);
    }
  });

  it('uses bounded blocks to isolate several widely separated paragraph edits', () => {
    const shared = '甲'.repeat(100_000);
    const replace = (edits: [number, string][]) => {
      let text = shared;
      for (const [index, value] of [...edits].reverse()) text = text.slice(0, index) + value + text.slice(index + 1);
      return text;
    };
    const left = replace([[20_000, '旧'], [50_000, '句'], [80_000, '原']]);
    const right = replace([[20_000, '新'], [50_000, '文'], [80_000, '改']]);
    const result = assertLossless(left, right);
    expect(result.coarse).toBe(false);
    expect(result.rows.flatMap(row => row.left).filter(item => item.changed).map(item => item.text).join('')).toBe('旧句原');
    expect(result.rows.flatMap(row => row.right).filter(item => item.changed).map(item => item.text).join('')).toBe('新文改');
    assertGraphemeBoundaries(left, right, result);
  });

  it('isolates a distant replacement, deletion and insertion in repetitive paragraph text', () => {
    const base = '甲乙丙丁'.repeat(25_000);
    const left = base.slice(0, 20_000) + '旧' + base.slice(20_001, 50_000) + '删' + base.slice(50_001);
    const right = base.slice(0, 20_000) + '新' + base.slice(20_001, 50_000)
      + base.slice(50_001, 80_000) + '添👩‍💻' + base.slice(80_000);
    const result = assertLossless(left, right);
    expect(result.coarse).toBe(false);
    expect(result.rows.flatMap(row => row.left).filter(item => item.changed).map(item => item.text).join('')).toBe('旧删');
    expect(result.rows.flatMap(row => row.right).filter(item => item.changed).map(item => item.text).join('')).toBe('新添👩‍💻');
    assertGraphemeBoundaries(left, right, result);
  });

  it('protects enormous combining and ZWJ graphemes while keeping their common surroundings', () => {
    for (const [oldCluster, newCluster] of [
      ['e' + '\u0301'.repeat(30_000), 'e' + '\u0301'.repeat(15_000) + '\u0300' + '\u0301'.repeat(14_999)],
      ['👩' + '‍👩'.repeat(10_000), '👩' + '‍👩'.repeat(5_000) + '‍👨' + '‍👩'.repeat(4_999)],
    ]) {
      const left = '前'.repeat(10_000) + oldCluster + '后'.repeat(10_000);
      const right = '前'.repeat(10_000) + newCluster + '后'.repeat(10_000);
      const result = assertLossless(left, right);
      expect(result.coarse).toBe(true);
      expect(result.rows.flatMap(row => row.left).filter(item => item.changed).map(item => item.text).join('')).toBe(oldCluster);
      expect(result.rows.flatMap(row => row.right).filter(item => item.changed).map(item => item.text).join('')).toBe(newCluster);
      assertGraphemeBoundaries(left, right, result);
    }
  });

  it('bounds scattered edits and preserves boundaries even when regional-indicator parity differs', () => {
    const left = Array.from({ length: 500 }, () => '甲'.repeat(199) + '旧').join('');
    const right = Array.from({ length: 500 }, () => '甲'.repeat(199) + '新').join('');
    const scattered = assertLossless(left, right);
    expect(scattered.coarse).toBe(true);
    assertGraphemeBoundaries(left, right, scattered);
    const flagsLeft = '前'.repeat(10_000) + '🇨🇳'.repeat(3_000) + '尾'.repeat(10_000);
    const flagsRight = '前'.repeat(10_000) + '🇯' + '🇨🇳'.repeat(3_000) + '尾'.repeat(10_000);
    const flags = assertLossless(flagsLeft, flagsRight);
    assertGraphemeBoundaries(flagsLeft, flagsRight, flags);
  });

  it('bounds dense local edits, many changed lines and total input size', () => {
    expect(assertLossless('甲'.repeat(1_000), '乙'.repeat(1_000)).coarse).toBe(true);
    expect(assertLossless('甲\n'.repeat(8_000), '乙\n'.repeat(8_000)).coarse).toBe(true);
    const beyondLines = assertLossless('甲\n'.repeat(12_001), '乙\n'.repeat(12_001));
    expect(beyondLines.coarse).toBe(true);
    expect(beyondLines.rows).toHaveLength(1);
    const huge = assertLossless('a'.repeat(2_100_000), 'b'.repeat(2_100_000));
    expect(huge.coarse).toBe(true);
    expect(huge.rows).toHaveLength(1);
  });

  it('falls back before too many alternating display rows or fragments reach the UI', () => {
    const left = Array.from({ length: 1_200 }, (_, i) => `锚点${i}\n旧${i}\n`).join('');
    const right = Array.from({ length: 1_200 }, (_, i) => `锚点${i}\n新${i}\n`).join('');
    const result = assertLossless(left, right);
    expect(result.coarse).toBe(true);
    expect(result.rows).toHaveLength(1);
    const manyParts = assertLossless(
      Array.from({ length: 1_700 }, (_, i) => `a${i}Xz\n`).join(''),
      Array.from({ length: 1_700 }, (_, i) => `a${i}Yz\n`).join(''),
    );
    expect(manyParts.coarse).toBe(true);
    expect(manyParts.rows).toHaveLength(1);
  });

  it('losslessly compares deterministic mixed-Unicode synthetic samples', () => {
    const alphabet = ['甲', '乙', '𠮷', 'e\u0301', '👩‍💻', '\r\n', '\r', '\n', ' ', '\t', '，', '\ud800'];
    let state = 0x12345678;
    const next = () => { state ^= state << 13; state ^= state >>> 17; state ^= state << 5; return state >>> 0; };
    const sample = () => Array.from({ length: next() % 35 }, () => alphabet[next() % alphabet.length]).join('');
    for (let i = 0; i < 300; i++) assertLossless(sample(), sample());
  });
});

it('worker returns the diff and rejects malformed requests with an error message', async () => {
  const postMessage = vi.fn();
  const originalHandler = Object.getOwnPropertyDescriptor(globalThis, 'onmessage');
  vi.stubGlobal('postMessage', postMessage);
  try {
    await import('./historyDiff.worker');
    const receive = (globalThis as unknown as { onmessage: (event: { data: unknown }) => void }).onmessage;
    receive({ data: { left: '甲\r\n', right: '乙\n' } });
    assertLossless('甲\r\n', '乙\n', postMessage.mock.calls[0][0] as DiffResult);
    for (const data of [null, undefined, 'text', {}, { left: 1, right: '乙' }, { left: '甲', right: [] }]) {
      receive({ data });
      expect(postMessage.mock.lastCall?.[0]).toEqual({ error: expect.any(String) });
    }
  } finally {
    vi.unstubAllGlobals();
    if (originalHandler) Object.defineProperty(globalThis, 'onmessage', originalHandler);
    else Reflect.deleteProperty(globalThis, 'onmessage');
  }
});
