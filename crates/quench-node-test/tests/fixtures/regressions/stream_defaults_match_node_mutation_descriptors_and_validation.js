const s = require('stream');
function snapshot() {
  console.log(JSON.stringify([s.getDefaultHighWaterMark(), s.getDefaultHighWaterMark(true),
    new s.Readable({read(){}}).readableHighWaterMark,
    new s.Writable({write(c,e,cb){cb()}}).writableHighWaterMark]));
}
snapshot();
for (const [mode,value] of [[false,1024],[true,7],[false,0]]) {
  s.setDefaultHighWaterMark(mode,value); snapshot();
}
for (const value of [undefined,null,'2',1.5,-1,Infinity,NaN]) {
  try { s.setDefaultHighWaterMark(false,value); console.log('accepted'); }
  catch (e) { console.log(JSON.stringify([e.name,e.code,e.message])); }
}
for (const name of ['getDefaultHighWaterMark','setDefaultHighWaterMark']) {
  const f=s[name],d=Object.getOwnPropertyDescriptor(s,name);
  console.log(JSON.stringify([f.name,f.length,!!f.prototype,d.writable,d.enumerable,d.configurable]));
}
