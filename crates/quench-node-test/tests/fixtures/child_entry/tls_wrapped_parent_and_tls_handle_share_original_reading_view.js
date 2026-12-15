'use strict';
const net=require('net'),tls=require('tls'),fs=require('fs');const output=[];
const root=__FIXTURE_KEYS__;
const server=tls.createServer({key:fs.readFileSync(root+'agent1-key.pem'),cert:fs.readFileSync(root+'agent1-cert.pem')}).listen(0,()=>{
 const plain=net.connect(server.address().port,()=>{
  const secure=tls.connect({socket:plain,rejectUnauthorized:false},()=>{
   const parent=plain._handle,handle=secure._handle,descriptor=Object.getOwnPropertyDescriptor(parent,'reading');
   output.push([typeof descriptor.get,typeof descriptor.set,parent.reading===handle.reading]);
   handle.reading=false;output.push(parent.reading);parent.reading=true;output.push(handle.reading);
   secure.destroy();server.close(()=>console.log(JSON.stringify(output)));
  });
 });
});
