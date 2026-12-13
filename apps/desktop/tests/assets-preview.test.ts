import { expect, it } from 'vitest'
import { rasterSource, type ImagePayload } from '../src/assets/preview'
import { sizeLabel } from '../src/assets/display'

function payload(mimeType:string, bytes:number[]):ImagePayload {
  return {assetId:'a',versionId:'v',mimeType,width:1,height:1,bytesBase64:Buffer.from(bytes).toString('base64')}
}
it('returns a version-bound image source for supported native raster replies',()=>{
  const png=payload('image/png',[137,80,78,71,13,10,26,10])
  expect(rasterSource(png,'a','v')).toEqual({assetId:'a',versionId:'v',mimeType:'image/png',width:1,height:1,src:'data:image/png;base64,'+png.bytesBase64})
  expect(rasterSource(payload('image/jpeg',[255,216,255,224]),'a').mimeType).toBe('image/jpeg')
  expect(rasterSource(payload('image/gif',Array.from(Buffer.from('GIF89a fixture'))),'a').mimeType).toBe('image/gif')
  expect(rasterSource(payload('image/webp',Array.from(Buffer.from('RIFF0000WEBP fixture'))),'a').mimeType).toBe('image/webp')
})
it('refuses mismatched version, identity, raster type or invalid dimensions',()=>{
  const png=payload('image/png',[137,80,78,71,13,10,26,10])
  for(const invalid of [{...png,assetId:'other'}, {...png,versionId:'old'}, {...png,mimeType:'application/octet-stream'},
    {...png,mimeType:'image/jpeg'}, {...png,width:0}, {...png,bytesBase64:'?'}]){
    expect(()=>rasterSource(invalid,'a','v')).toThrow('ASSET_PREVIEW_INVALID')
  }
})
it('identifies byte quantities with binary size units',()=>{
  expect(sizeLabel(0)).toBe('0 B')
  expect(sizeLabel(1536)).toBe('1.5 KiB')
  expect(sizeLabel(2**20)).toBe('1 MiB')
})
