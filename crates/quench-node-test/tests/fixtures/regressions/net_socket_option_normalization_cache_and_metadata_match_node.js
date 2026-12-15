const net=require('net');const out=[];
const socket=new net.Socket({noDelay:false,keepAlive:true,keepAliveInitialDelay:1000});
socket._handle={setNoDelay(...args){out.push(['nodelay',args,this===socket._handle]);return 0;},setKeepAlive(...args){out.push(['keepalive',args,this===socket._handle]);return 0;}};
for(const enable of [undefined,true,true,false,false])out.push(['returnNoDelay',socket.setNoDelay(enable)===socket]);
for(const args of [[true,1000],[true,2000],[true,3000],[false,4000],[false,5000],[true,0],[{enable:true,initialDelay:1234,interval:3456,count:9}]])out.push(['returnKeepAlive',socket.setKeepAlive(...args)===socket]);
out.push(['metadata',net.Socket.prototype.setNoDelay.name,net.Socket.prototype.setNoDelay.length,net.Socket.prototype.setKeepAlive.name,net.Socket.prototype.setKeepAlive.length]);
socket._handle=null;socket.destroy();console.log(JSON.stringify(out));
