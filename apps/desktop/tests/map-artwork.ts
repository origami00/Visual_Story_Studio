// Synthetic coastline used only by map browser fixtures.
export function picture(version:string) {
  const canvas=document.createElement('canvas');canvas.width=630;canvas.height=390
  const ctx=canvas.getContext('2d')!
  const alt=version!=='original'
  ctx.fillStyle=alt?'#24495d':'#173945';ctx.fillRect(0,0,630,390)
  for(let i=1;i<11;i++){
    ctx.beginPath();ctx.ellipse(270,204,45+i*16,22+i*12,-.53,0,Math.PI*2)
    ctx.strokeStyle='#7fb4bc56';ctx.lineWidth=1.2;ctx.stroke()
  }
  ctx.beginPath();ctx.moveTo(0,0);ctx.lineTo(250,0);ctx.lineTo(285,56);ctx.lineTo(258,89)
  ctx.lineTo(338,100);ctx.lineTo(294,149);ctx.lineTo(235,138);ctx.lineTo(211,183);ctx.lineTo(132,196)
  ctx.lineTo(114,232);ctx.lineTo(153,277);ctx.lineTo(109,304);ctx.lineTo(0,316);ctx.closePath()
  ctx.fillStyle=alt?'#cfc19d':'#d4bc91';ctx.fill();ctx.strokeStyle='#ffe3b2';ctx.lineWidth=2;ctx.stroke()
  ctx.beginPath();ctx.ellipse(458,218,58,24,-.34,0,Math.PI*2);ctx.fill();ctx.stroke()
  ctx.font='16px sans-serif';ctx.fillStyle='#e7efe5';ctx.fillText('潮 岬',446,68);ctx.fillText('N',595,38)
  ctx.beginPath();ctx.moveTo(601,45);ctx.lineTo(601,71);ctx.stroke()
  return canvas.toDataURL('image/png').split(',')[1]
}

