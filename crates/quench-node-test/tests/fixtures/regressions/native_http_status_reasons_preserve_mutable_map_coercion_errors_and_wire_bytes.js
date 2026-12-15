const http=require('http'),net=require('net'),codes=http.STATUS_CODES,marker={},out=[],saved=Object.getOwnPropertyDescriptors(codes);
const initial=[Object.keys(codes).map(k=>[k,codes[k],Object.getOwnPropertyDescriptor(codes,k)]),Object.getOwnPropertyDescriptor(http,'STATUS_CODES').writable,Object.getPrototypeOf(codes)===Object.prototype];
const cases=[
 ['head-default',r=>r.writeHead(200)],
 ['cached-default-map-mutation',r=>{codes[200]='New';r.writeHead(200)}],
 ['custom-message-accessor',(r,events)=>{Object.defineProperty(r,'statusMessage',{configurable:true,get(){events.push('get');return 'Custom'}});r.writeHead(200)}],
 ['implicit-default',r=>{r.statusCode=451;r.end('x')}],
 ['map-mutation',r=>{codes[600]='Changed';r.statusCode=600;r.end('x')}],
 ['map-falsy',r=>{codes[601]=0;r.statusCode=601;r.end('x')}],
 ['map-replacement',r=>{codes[602]='Captured';http.STATUS_CODES={602:'Wrong'};r.writeHead(602)}],
 ['explicit-empty',r=>r.writeHead(200,'')],
 ['existing-empty',r=>{r.statusMessage='';r.writeHead(404)}],
 ['existing-number',r=>{r.statusMessage=123;r.writeHead(200)}],
 ['existing-object',(r,events)=>{r.statusMessage={toString(){events.push('convert');return 'Object Reason'}};r.writeHead(200)}],
 ['latin1',r=>r.writeHead(200,'caf\u00e9')],
 ['invalid-crlf',r=>r.writeHead(201,'bad\r\nInjected: x')],
 ['invalid-wide',r=>r.writeHead(202,'bad\u010d')],
 ['invalid-del',r=>r.writeHead(203,'bad\x7f')],
 ['status-object',r=>r.writeHead({})],
 ['status-array',r=>r.writeHead([])],
 ['status-string',r=>r.writeHead('201')],
 ['status-fraction',r=>r.writeHead(201.7)],
 ['status-wrap',r=>r.writeHead(2**32+200)],
 ['map-throw',r=>{Object.defineProperty(codes,500,{configurable:true,get(){throw marker}});r.writeHead(500)}],
 ['message-accessor',(r,events)=>{let value='';Object.defineProperty(r,'statusMessage',{configurable:true,get(){events.push('get');return value},set(v){events.push(['set',v]);value=v}});r.writeHead(200)}],
];
const server=http.createServer((req,res)=>{const i=Number(req.url.slice(1)),events=[];res.sendDate=false;let error=null;try{cases[i][1](res,events)}catch(e){error=[e.name,e.code,e.message,e===marker]}
 const value=res.statusMessage;out[i]=[cases[i][0],error,res.statusCode,typeof value,typeof value==='string'||typeof value==='number'?value:null,!!res.headersSent,events.slice()];
 http.STATUS_CODES=codes;for(const key of Object.keys(codes))if(!(key in saved))delete codes[key];for(const [k,d]of Object.entries(saved))Object.defineProperty(codes,k,d);
 if(error){res.statusMessage='OK';res.statusCode=200}if(!res.finished)res.end('x');});
server.listen(0,'127.0.0.1',()=>{let i=0;function next(){const parts=[];const socket=net.connect(server.address().port,'127.0.0.1',()=>socket.write(`GET /${i} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n`));socket.on('data',b=>parts.push(b));socket.on('end',()=>{out[i].push(Buffer.concat(parts).toString('latin1').split('\r\n')[0]);if(++i<cases.length)next();else server.close(()=>console.log(JSON.stringify([initial,out])))});}next();});

