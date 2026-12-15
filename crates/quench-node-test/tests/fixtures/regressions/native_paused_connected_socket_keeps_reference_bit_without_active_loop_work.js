'use strict';
const net=require('net'),assert=require('assert');const output=[];
const server=net.createServer(socket=>socket.unref()).listen(0,()=>{
 const client=net.connect(server.address().port,()=>output.push(['connected',client._handle.hasRef(),client.isPaused()]));client.pause();
 setTimeout(()=>assert.fail('idle referenced socket kept event loop alive'),100).unref();
}).unref();
process.on('exit',()=>console.log(JSON.stringify(output)));
