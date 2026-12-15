const os=require('node:os'),out=[];
const original=Buffer.from;Buffer.from=()=>{throw Error('public Buffer.from')};
try{
 for(const encoding of [undefined,'utf8','UTF-8','hex','base64','base64url','ascii','latin1','binary','utf16le','ucs2','buffer','BUFFER','not-encoding',null,0,false,{},new String('hex')]){
  const events=[],value=os.userInfo({get encoding(){events.push('encoding');return encoding}});
  out.push([events,Object.getPrototypeOf(value)===null,Object.keys(value),value]);
 }
 for(const options of [undefined,null,1,'hex',()=>{}])out.push(os.userInfo(options));
 for(const thrown of [17,'error',Symbol.for('marker'),new Error('getter')]){
  try{os.userInfo({get encoding(){throw thrown}})}catch(e){out.push(e===thrown)}
 }
 const environment=process.env;
 for(const home of ['', '/different-home','😀///']){process.env.HOME=home;out.push([os.homedir(),os.userInfo().homedir])}
 delete process.env.HOME;out.push([os.homedir(),os.userInfo().homedir]);
}finally{Buffer.from=original}
console.log(JSON.stringify(out));
