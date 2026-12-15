const net=require('net');const out=[];
const server=net.createServer(socket=>socket.end()).listen(0,()=>{
 const address=server.address();out.push(['server',address.address,address.family]);
 const client=net.connect(address.port,()=>{
  const local={},peer={};const handle=client._handle;
  out.push(['status',handle.getsockname(local),handle.getpeername(peer)]);
  out.push(['endpoints',local.address,local.family,peer.address,peer.family,peer.port===address.port]);
 });
 client.on('close',()=>server.close(()=>console.log(JSON.stringify(out))));
});
