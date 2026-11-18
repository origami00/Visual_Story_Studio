import { describe, expect, it } from 'vitest';
import { frames, sameOriginPath } from './protocol';

describe('synthetic protocol guards', () => {
  it('preserves exact same origin relative request', () => expect(sameOriginPath('/api/events?mode=live', 'http://127.0.0.1:4310')).toBe('/api/events?mode=live'));
  it.each(['https://evil.invalid/api', '//127.0.0.1:4311/api', 'http://127.0.0.1:4311/api', 'api/events'])('rejects non-relative target %s', path => expect(() => sameOriginPath(path, 'http://127.0.0.1:4310')).toThrow());
  it('parses CRLF frame and cursor', () => expect(frames('id: g:1\r\ndata: {"total":1}\r\n\r\n')).toEqual([{ cursor: 'g:1', total: 1 }]));
  it('rejects missing cursor', () => expect(() => frames('data: {"total":1}\n\n')).toThrow());
  it('rejects invalid payload', () => expect(() => frames('id: g:1\ndata: {"total":"bad"}\n\n')).toThrow());
});
