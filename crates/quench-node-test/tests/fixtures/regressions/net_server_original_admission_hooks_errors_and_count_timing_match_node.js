'use strict';
const net=require('net');const output=[];
const server=net.createServer().listen(0,()=>{
 const original=server._handle.onconnection;
 output.push(['metadata',original.name,original.length,Object.hasOwn(original,'prototype')]);
 server.maxConnections={valueOf(){output.push('limit');return 0;}};
 const handle={
  get getsockname(){output.push('get-local');return function(info){output.push(['local',this===handle,Object.getPrototypeOf(info)===null]);info.address='local';info.port=12;info.family='IPv4';};},
  get getpeername(){output.push('get-peer');return function(info){output.push(['peer',this===handle,Object.getPrototypeOf(info)===null]);info.address='remote';info.port=34;info.family='IPv6';};},
  get close(){output.push('get-close');return function(){output.push(['close',this===handle]);};},
 };
 server.on('drop',info=>output.push(['drop',Object.getPrototypeOf(info)===null,info]));
 original.call(server._handle,0,handle);
 server.once('error',error=>output.push(['error',error.name,error.code,error.errno,error.syscall,error.message]));
 original.call(server._handle,-22,undefined);
 let synchronous=true;
 const returned=server.getConnections((error,count)=>{
  output.push(['count',error===null,count,synchronous]);
  server.close(()=>console.log(JSON.stringify(output)));
 });
 output.push(['return',returned===server,server.getConnections.name,server.getConnections.length]);
 synchronous=false;
});
