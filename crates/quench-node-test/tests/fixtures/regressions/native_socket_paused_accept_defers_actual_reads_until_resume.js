'use strict';
const net=require('net'),assert=require('assert');const out=[];
const server=net.createServer({pauseOnConnect:true},socket=>{
 socket.on('data',data=>{out.push(['data',data.toString()]);socket.end();});
 setTimeout(()=>{
  out.push(['paused',socket.bytesRead,socket.readableFlowing,socket.isPaused()]);assert.strictEqual(socket.bytesRead,0);socket.resume();
 },20);
}).listen(0,()=>{
 const client=net.connect(server.address().port,()=>client.write('payload'));
 client.on('close',()=>server.close(()=>console.log(JSON.stringify(out))));
});
