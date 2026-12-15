const http=require('http'),net=require('net');
(async()=>{const rows=[];for(const [te,early] of [...['chunkedchunked','gzip','chunked, chunked','chunked, gzip','gzip, chunked','CHUNKED'].map(te=>[te,false]),['gzip',true]])await new Promise(resolve=>{
 const events=[];const s=http.createServer((req,res)=>{events.push('request');res.sendDate=false;if(early)res.end('early');req.on('data',b=>events.push('data:'+b));req.on('end',()=>{events.push('end');res.end('ok')})});
 s.listen(0,'127.0.0.1',()=>{let wire='';const c=net.connect(s.address().port,'127.0.0.1',()=>c.write('POST / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: '+te+'\r\nConnection: close\r\n\r\n1\r\nA\r\n0\r\n\r\n'));c.setEncoding('utf8');c.on('data',b=>wire+=b);c.on('end',()=>s.close(()=>{rows.push([te,early,events,wire.startsWith('HTTP/1.1 400')?wire:[wire.split('\r\n')[0],wire.split('\r\n\r\n')[1]]]);resolve()}));});
});console.log(JSON.stringify(rows))})();
