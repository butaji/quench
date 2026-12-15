const net=require('net');let client;
const server=net.createServer(socket=>{setTimeout(()=>{
console.log(JSON.stringify([socket.readableLength,socket.bytesRead,socket.readableFlowing==null]));
const data=socket.read();console.log(JSON.stringify(Array.from(data)));socket.end(data);socket.on('close',()=>server.close());
},100);});
server.listen(0,'127.0.0.1',()=>{client=net.connect(server.address().port,'127.0.0.1',()=>client.end(Buffer.from([0,127,128,255])));client.on('data',data=>console.log(JSON.stringify(Array.from(data))));});
