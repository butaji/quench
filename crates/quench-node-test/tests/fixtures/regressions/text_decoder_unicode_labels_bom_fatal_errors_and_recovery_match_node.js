const out=[];
for(const label of ['utf8','utf-16','utf-16be','ascii'])for(const fatal of [false,true])for(const ignoreBOM of [false,true]){
 const decoder=new TextDecoder(label,{fatal,ignoreBOM});
 for(const bytes of [[],[65],[239,187,191,65],[255,254,65,0],[254,255,0,65],[0,216],[0,216,65],[195,40]]){
  try{out.push([label,fatal,ignoreBOM,decoder.encoding,decoder.decode(new Uint8Array(bytes))])}
  catch(e){out.push([label,fatal,ignoreBOM,e.name,e.code,e.message])}
 }
}
for(const label of ['bogus','replacement','iso-2022-cn','\u00a0utf-8\u00a0'])try{new TextDecoder(label)}catch(e){out.push([label,e.name,e.code,e.message])}
console.log(JSON.stringify(out));
