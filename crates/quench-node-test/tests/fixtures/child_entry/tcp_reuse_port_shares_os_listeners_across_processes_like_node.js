const assert=require('assert'),net=require('net'),cp=require('child_process');
const hosts=['127.0.0.1','::'];const result=[];
function next(){if(!hosts.length){console.log(JSON.stringify(result));return}
 const host=hosts.shift();const first=net.createServer();
 first.listen({host,port:0,reusePort:true},()=>{
  const port=first.address().port;const second=net.createServer();
  second.listen({host,port,reusePort:true},()=>{
   assert.strictEqual(second.address().port,port);
   const source="const net=require('net');const server=net.createServer();server.listen({host:process.env.HOST,port:+process.env.PORT,reusePort:true},()=>server.close(()=>console.log('bound')));";
   const child=cp.spawnSync(process.execPath,['-e',source],{env:{...process.env,HOST:host,PORT:port}});
   assert.strictEqual(child.status,0,child.stderr.toString());
   assert.strictEqual(child.stdout.toString(),'bound\n');
   result.push([first.address().family,second.address().family,true]);
   second.close(()=>first.close(next));
  });
 });
}next();
