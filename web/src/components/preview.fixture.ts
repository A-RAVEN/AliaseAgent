export function previewPart(from:number,to:number,more=false,track=1){
  const raw=new Uint8Array(44+2*(to-from));
  const dv=new DataView(raw.buffer);
  raw.set(new TextEncoder().encode('RIFF'));raw.set(new TextEncoder().encode('WAVEfmt '),8);raw.set(new TextEncoder().encode('data'),36);
  dv.setUint32(16,16,true);dv.setUint16(20,1,true);dv.setUint16(22,1,true);
  dv.setUint32(24,1000,true);dv.setUint32(28,2000,true);dv.setUint16(34,16,true);
  dv.setUint32(4,raw.length-8,true);dv.setUint16(32,2,true);dv.setUint32(40,raw.length-44,true);
  for(let i=from;i<to;i++)dv.setInt16(44+(i-from)*2,i,true);
  return {startMs:from,endMs:to,nextMs:more?to:undefined,firstSample:from,frames:to-from,
    track:{track},samplePrecisionMs:1,wav:btoa(String.fromCharCode(...raw))};
}
