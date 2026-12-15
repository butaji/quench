// timeout: 10
const net=require('net'),assert=require('assert');const path='\0quench-abstract-'+process.pid;
const server=net.createServer(socket=>socket.end('abstract'));server.listen(path,()=>{assert.strictEqual(server.address(),path);const client=net.connect(path);let result='';client.setEncoding('utf8');client.on('data',chunk=>result+=chunk);client.on('end',()=>{assert.strictEqual(result,'abstract');client.end()});client.on('close',()=>server.close(()=>{const again=net.createServer();again.listen(path,()=>again.close(()=>console.log('kernel abstract close and rebind')))}));});
