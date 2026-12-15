const net=require('net'),assert=require('assert');const marker={};let client;const out=[];
const server=net.createServer(socket=>socket.end()).listen(0,()=>{
 client=net.connect({port:server.address().port,noDelay:true});
 client._handle.setNoDelay=()=>{out.push('option');throw marker;};
 client.on('connect',()=>assert.fail('connect after original option exception'));
});
process.once('uncaughtException',(error,origin)=>{out.push([error===marker,origin]);client.destroy();server.close(()=>console.log(JSON.stringify(out)));});
