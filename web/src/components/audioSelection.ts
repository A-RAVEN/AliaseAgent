import type { CoreClient } from '../protocol';

type Part={wav:string;audioId?:string;startMs:number;endMs:number;nextMs?:number;
  frames?:number;firstSample?:number;samplePrecisionMs?:number;rmsDb?:number;track?:{track:number}};
type Selection={audioId:string;track:number;startMs:number;endMs:number};

// Reassemble bounded PCM responses as one seekable WAV. Only the first
// header survives; gain and the playback clock refer to the whole range.
export async function loadSelection(client:CoreClient,range:Selection,live:()=>boolean){
  let position=range.startMs, start=position, energy=0, weight=0;
  let header:Uint8Array<ArrayBuffer>|undefined, length=0, nextSample:number|undefined;
  const blocks:BlobPart[]=[];
  const problem=()=>Error(`试听中断，已读取至 ${(position/1000).toFixed(3)} 秒`);
  for(;;){
    let data:Part;
    try{data=await client.request<Part>('audio.preview',{...range,startMs:position})}
    catch(cause){throw Error(problem().message,{cause})}
    if(!live())throw Error('已取消');
    const precision=data.samplePrecisionMs??1;
    if((data.track&&data.track.track!==range.track)||(data.audioId&&data.audioId!==range.audioId)
      ||Math.abs(data.startMs-position)>precision||!(data.endMs>data.startMs)||data.endMs>range.endMs+precision
      ||(nextSample!=null&&data.firstSample!==nextSample))throw problem();
    const size=data.endMs-data.startMs;
    if(!blocks.length)start=data.startMs;
    if(data.rmsDb!=null){energy+=size*10**(data.rmsDb/10);weight+=size}
    let wav:Uint8Array<ArrayBuffer>;
    try{wav=Uint8Array.from(atob(data.wav),s=>s.charCodeAt(0))}catch{throw problem()}
    {
      if(wav.length<44)throw problem();
      const view=new DataView(wav.buffer);
      const bytes=wav.length-44;
      if(view.getUint32(0)!==0x52494646||view.getUint32(8)!==0x57415645||
        view.getUint32(36)!==0x64617461||view.getUint32(4,true)!==wav.length-8||
        view.getUint16(20,true)!==1||view.getUint16(34,true)!==16||
        view.getUint16(32,true)!==2*view.getUint16(22,true)||!bytes||
        view.getUint32(40,true)!==bytes||data.firstSample==null||data.frames==null||
        data.frames*view.getUint16(32,true)!==bytes||length+bytes>0xffffffff-36)throw problem();
      if(header&&header.subarray(12,40).some((x,i)=>x!==wav[12+i]))throw problem();
      header??=wav.slice(0,44);
      nextSample=data.firstSample+data.frames;
      blocks.push(wav.subarray(44));length+=bytes;
    }
    if(data.nextMs==null){
      if(Math.abs(data.endMs-range.endMs)>precision)throw problem();
      if(header){
        const view=new DataView(header.buffer);
        view.setUint32(4,length+36,true);view.setUint32(40,length,true);
        blocks.unshift(header);
      }
      return {blob:new Blob(blocks,{type:'audio/wav'}),start,end:data.endMs,rms:weight?10*Math.log10(energy/weight):undefined};
    }
    if(data.nextMs!==data.endMs||data.nextMs<=position||data.nextMs>=range.endMs)throw problem();
    position=data.nextMs;
  }
}
