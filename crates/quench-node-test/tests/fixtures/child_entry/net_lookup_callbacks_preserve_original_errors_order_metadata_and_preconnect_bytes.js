const net=require('net'),assert=require('assert'),cp=require('child_process'),result=[];
(async()=>{
for(const family of [undefined,4,6])for(const kind of ['original','ip','family'])await new Promise((resolve,reject)=>{
 const socket=new net.Socket(),trace=[],marker=Object.assign(new Error('original lookup failure'),{code:'ORIGINAL',errno:'original',syscall:'lookup-owner'});
 socket.on('lookup',(error,ip,type,host)=>trace.push(['lookup',error===marker,ip,type,host]));
 socket.on('connect',()=>reject(new Error('unexpected connect')));
 socket.on('error',error=>{try{
  if(kind==='original')assert.strictEqual(error,marker);
  else assert.strictEqual(error.code,kind==='ip'?'ERR_INVALID_IP_ADDRESS':'ERR_INVALID_ADDRESS_FAMILY');
  result.push([family,kind,trace,error.name,error.code,error.message,error.toString(),Object.keys(error),error.host,error.port]);resolve();
 }catch(error){reject(error)}});
 socket.connect({port:0,host:'lookup.invalid',family,lookup(host,options,callback){
  trace.push(['request',host,options.family,options.hints,options.all,callback.name,callback.length,Object.hasOwn(callback,'prototype')]);
  if(kind==='original')callback(marker);
  else if(options.all)callback(null,[{address:kind==='ip'?1:'127.0.0.1',family:kind==='family'?100:4}]);
  else callback(null,kind==='ip'?['127.0.0.1']:'127.0.0.1',kind==='family'?100:4);
  trace.push(['returned']);
 }});
 trace.push(['connected-call-returned']);
});
await new Promise((resolve,reject)=>{
 const server=net.createServer(peer=>peer.on('data',chunk=>{peer.end(chunk)}));server.on('error',reject);
 server.listen(0,'127.0.0.1',()=>{
  const trace=[],socket=net.connect({port:server.address().port,host:'custom.lookup',family:4,lookup(host,options,callback){trace.push([host,options.family,options.hints,options.all]);process.nextTick(()=>callback(null,'127.0.0.1',4))}});
  let bytes='';socket.on('error',reject);socket.on('data',chunk=>bytes+=chunk.toString('hex'));
  socket.on('end',()=>{try{assert.strictEqual(bytes,'0080ff');result.push(['bytes',bytes,trace]);server.close(resolve)}catch(error){reject(error)}});
  socket.write(Buffer.from([0,128,255]));
 });
});
const source='const net=require("net");const socket=net.connect({port:0,host:"custom.lookup",lookup(host,options,callback){console.log(callback.name,callback.length,Object.hasOwn(callback,"prototype"));}});console.log(socket._handle.hasRef());';
const child=cp.spawnSync(process.execPath,['-e',source],{encoding:'utf8',timeout:2000});assert.strictEqual(child.status,0);assert.strictEqual(child.error,undefined);result.push(['inactive',child.stdout]);
console.log(JSON.stringify(result));
})().catch(error=>{console.error(error);process.exitCode=1});
