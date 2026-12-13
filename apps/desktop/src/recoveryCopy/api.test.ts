import{expect,it}from'vitest'
import{imageSource,validMediaPage,validPage,type MediaEntry,type MediaImage,type TextPage}from'./api'
const page:TextPage={title:'合成',text:'原🙂\r\n',sha256:'a'.repeat(64),bytes:20,utf16Units:10,start:0,end:5,nextStart:5}
it('keeps exact page offsets and rejects surrogate fragments and inconsistent continuation',()=>{expect(validPage(page,0)).toBe(page);for(const bad of[{...page,start:1},{...page,end:4},{...page,nextStart:6},{...page,text:'原\ud800\r\n',end:4},{...page,sha256:'not-a-hash'},{...page,bytes:1},{...page,nextStart:null},{...page,bytes:Number.NaN}])expect(()=>validPage(bad,0)).toThrow('RECOVERY_COPY_INVALID')})

const key = (n: number) => '11111111-2222-4333-8444-' + n.toString().padStart(12, '0')
const asset = (n: number): MediaEntry => ({
  cursor: key(n), target: { kind: 'version', assetId: key(200), versionId: key(n) },
  title: '合成图', sourceName: '合成.png', version: n, mimeType: 'image/png', size: 1,
  sha256: 'a'.repeat(64), recordedStatus: 'available', canPreview: true,
})

it('requires strictly advancing pages of exact, typed version identities', () => {
  const items = Array.from({ length: 64 }, (_, i) => asset(i + 1))
  expect(validMediaPage({ items, nextAfter: key(64) }, null).items).toHaveLength(64)
  expect(validMediaPage({ items: [asset(65)], nextAfter: null }, key(64)).items).toHaveLength(1)
  for (const bad of [
    { items: [asset(64)], nextAfter: null },
    { items: [asset(65), asset(65)], nextAfter: null },
    { items: [asset(65)], nextAfter: key(65) },
    { items: [{ ...asset(65), cursor: key(66) }], nextAfter: null },
  ]) expect(() => validMediaPage(bad, key(64))).toThrow('RECOVERY_COPY_INVALID')
})

it('only produces a raster source for the exact selected media version, digest and size', () => {
  const chosen = asset(1)
  // Browser raster decoding is exercised separately with generated PNG pixels.
  const image: MediaImage = { target: chosen.target, sha256: chosen.sha256, mimeType: 'image/png',
    width: 1, height: 1, bytesBase64: 'AA==' }
  expect(imageSource(image, chosen)).toBe('data:image/png;base64,AA==')
  for (const bad of [
    { ...image, target: asset(2).target }, { ...image, sha256: 'b'.repeat(64) },
    { ...image, mimeType: 'image/svg+xml' }, { ...image, bytesBase64: 'AABC' },
    { ...image, bytesBase64: ' A==' }, { ...image, height: 100000 },
  ]) expect(() => imageSource(bad, chosen)).toThrow('RECOVERY_COPY_INVALID')
})
