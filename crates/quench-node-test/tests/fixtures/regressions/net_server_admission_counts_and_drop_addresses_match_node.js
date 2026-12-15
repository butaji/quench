'use strict';
const net=require('net'),assert=require('assert');const output=[];
const server=net.createServer(socket=>{
 output.push(['accepted',server._connections,socket.server===server,socket._server===server]);
 socket.on('data',data=>socket.write(data));
});
server.maxConnections=1;
server.on('drop',info=>{
 output.push(['drop',server._connections,Object.getPrototypeOf(info)===null,info.localPort===server.address().port,typeof info.remotePort,info.localFamily,info.remoteFamily]);
});
server.listen(0,()=>{
 const first=net.connect(server.address().port,()=>first.write('one'));
 first.once('data',()=>{
  const second=net.connect(server.address().port);
  second.once('close',()=>{
   output.push(['beforeDestroy',server._connections]);first.destroy();
   server.getConnections((error,count)=>{output.push(['count',error===null,count]);server.close(()=>console.log(JSON.stringify(output)));});
  });
 });
});
