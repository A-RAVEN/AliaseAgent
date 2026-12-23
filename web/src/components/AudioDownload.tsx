import type {CoreClient} from '../protocol';

export async function verifiedBlob(parts:Uint8Array<ArrayBuffer>[],mime:string,size:number,digest?:string){
 const blob=new Blob(parts,{type:mime});
 if(blob.size!==size)throw Error('文件不完整，请重试。');
 if(digest){
   const hash=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',await blob.arrayBuffer())),v=>v.toString(16).padStart(2,'0')).join('');
   if(hash!==digest)throw Error('文件校验失败，请重新打开。');
 }
 return blob;
}
export async function mediaBlob(client:CoreClient,videoId:string,media:{bytes:number;mimeType?:string;sha256?:string},live:()=>boolean){
 const parts:Uint8Array<ArrayBuffer>[]=[];
 for(let offset=0;live()&&offset<media.bytes;){
   const page=await client.request<{data:string;nextOffset:number}>('video.read',{videoId,offset});
   const bytes=Uint8Array.from(atob(page.data),c=>c.charCodeAt(0));
   if(!bytes.length||page.nextOffset!==offset+bytes.length||page.nextOffset>media.bytes)throw Error('媒体读取范围异常');
   parts.push(bytes);offset=page.nextOffset;
 }
 if(!live())throw Error('已取消');
 return verifiedBlob(parts,media.mimeType||'video/mp4',media.bytes,media.sha256);
}

type Picker=(options:{suggestedName:string})=>Promise<FileSystemFileHandle>;
export async function download(name:string,read:()=>Promise<Blob>){
 try{
   const picker=(window as Window & {showSaveFilePicker?:Picker}).showSaveFilePicker;
   const file=await picker?.call(window,{suggestedName:name});
   const blob=await read();
   if(file){
     const stream=await file.createWritable();
     try{await stream.write(blob);await stream.close()}
     catch(e){await stream.abort().catch(()=>{});throw e}
   }else{
     const a=document.createElement('a');
     a.download=name;a.href=URL.createObjectURL(blob);
     a.click();setTimeout(()=>URL.revokeObjectURL(a.href),60000);
   }
 }catch(e){
   if((e as Error).name!=='AbortError')throw Error('下载未完成。请检查原件权限或换个位置重试。');
 }
}
