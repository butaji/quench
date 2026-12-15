const {spawn}=require('child_process');
const child=`process.on('message',m=>{process.send({map:m.map instanceof Map&&m.map.get(1),self:m.self===m,big:m.big+1n,date:m.date instanceof Date,bytes:[...m.bytes]});process.disconnect()})`;
const c=spawn(process.execPath,['-e',child],{stdio:['inherit','inherit','inherit','ipc'],serialization:'advanced'});
const message={map:new Map([[1,'one']]),big:41n,date:new Date(0),bytes:new Uint8Array([1,2,3])};message.self=message;
c.on('message',reply=>console.log(JSON.stringify(reply,(k,v)=>typeof v==='bigint'?`${v}n`:v)));
c.on('exit',code=>console.log('exit',code));
c.send(message);
