const z=require('zlib');
const fractional=z.createDeflate({level:1.5,strategy:1.5});console.log(fractional._level,fractional._strategy);fractional.destroy();
for (const mode of ['Gzip','Gunzip','Deflate','InflateRaw']) {
  for (const name of ['windowBits','level','memLevel','strategy','chunkSize','flush','finishFlush','maxOutputLength','rejectGarbageAfterEnd','dictionary']) {
    for (const value of [undefined,NaN,null,'bad',-Infinity,0,1.5,10000]) {
      try { const engine=new z[mode]({[name]:value});engine.destroy();console.log(mode,name,String(value),'ok'); }
      catch(e){ console.log(mode,name,String(value),e.name,e.code,e.message); }
    }
  }
}
for (const mode of ['BrotliCompress','ZstdCompress']) {
  for (const params of [{'10000':0},{'0':0,'00':0},{'0':'bad'}]) {
    try{new z[mode]({params});console.log(mode,'ok')}
    catch(e){console.log(mode,e.name,e.code,e.message)}
  }
}
for (const mode of ['Gzip','Gunzip','BrotliCompress']) {
  const trace=[];
  const opts={};
  for(const name of ['windowBits','level','memLevel','strategy','params','dictionary','chunkSize','flush','finishFlush','maxOutputLength','rejectGarbageAfterEnd','info'])
    Object.defineProperty(opts,name,{get(){trace.push(name);return undefined}});
  const engine=new z[mode](opts);engine.destroy();console.log(mode,JSON.stringify(trace));
}
