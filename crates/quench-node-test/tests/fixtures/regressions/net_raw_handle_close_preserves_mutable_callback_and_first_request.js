'use strict';
const net=require('net');const output=[];
const server=net.createServer(socket=>socket.on('close',()=>server.close(()=>console.log(JSON.stringify(output))))).listen(0,()=>{
 const client=net.connect(server.address().port,()=>setImmediate(()=>{
  const handle=client._handle;
  handle.close(function(){output.push(['first',this===handle]);});
  const key=Object.getOwnPropertySymbols(handle).find(key=>key.description==='handle_onclose');
  output.push(['symbol',!!key]);
  handle[key]=function(){output.push(['replacement',this===handle]);};
  handle.close(()=>output.push('second'));
 }));
});
