const net=require('net'),events=[];const fresh=new net.Socket();fresh.end(()=>events.push(['fresh',fresh.writable]));
const server=net.createServer(socket=>{let body='';socket.setEncoding('utf8');socket.on('data',chunk=>body+=chunk);socket.on('end',()=>{events.push(['received',body]);socket.end()})});
server.listen(0,'127.0.0.1',()=>{
 const socket=new net.Socket({highWaterMark:0});socket.connect(server.address().port,'127.0.0.1');socket.cork();
 socket.write('hé',()=>events.push(['write',socket.bytesWritten]));socket.end('😀',()=>events.push(['finish',socket.bytesWritten,socket.writable]));events.push(['queued',socket.bytesWritten]);
 socket.on('close',()=>server.close(()=>console.log(JSON.stringify(events))));
});
