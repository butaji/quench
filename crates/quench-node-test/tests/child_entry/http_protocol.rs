//! Node child-process conformance tests: http protocol.

use super::*;

#[test]
fn http_agent_pool_names_preserve_property_reads_and_coercion() {
    compare_node_stream_source(
        r#"
const agent=new(require('http').Agent)();
for(const options of [undefined,{}, {host:'a',port:80},{host:'a',port:0,localAddress:'b',family:4,socketPath:'/tmp/socket'},{family:'4'},{family:6}]) console.log(agent.getName(options));
const log=[];
const value={ [Symbol.toPrimitive](hint){log.push(hint);return 'custom';} };
const options={get host(){log.push('host');return value},get port(){log.push('port');return value},get localAddress(){log.push('localAddress');return value},get family(){log.push('family');return 6},get socketPath(){log.push('socketPath');return value}};
console.log(agent.getName(options));console.log(JSON.stringify(log));
agent.destroy();
"#,
    );
}

#[test]
fn http_response_preserves_http10_close_framing_raw_send_and_date_setting() {
    compare_node_stream_source(
        r#"
'use strict';
const http=require('http'),net=require('net');
let index=0,dateReads=0;
const cases=[['1.0',false,false],['1.0',true,false],['1.0',false,true],['1.1',false,true],['1.0',false,false,false]];
function next(){
 if(index===cases.length)return;
 const [version,split,length,head=true]=cases[index++];dateReads=0;
 const server=http.createServer((req,res)=>{
  const f=res._send;console.log(JSON.stringify(['method',f.name,f.length,Object.hasOwn(f,'prototype'),Object.hasOwn(res,'_send')]));
  Object.defineProperty(res,'sendDate',{get(){dateReads++;return false},configurable:true});
  const headers={'Content-Type':'text/plain'};
  if(length)headers['Content-Length']='6';
  if(head)res.writeHead(200,headers);else for(const key of Object.keys(headers))res.setHeader(key,headers[key]);
  if(split){res.write('hel');res._send('');res.write('lo\n');res._send('');res.end()}
  else res.end('hello\n');
 });
 server.listen(0,()=>{
  const client=net.createConnection(server.address().port);let data='';
  client.setEncoding('utf8');client.on('connect',()=>client.write(`GET / HTTP/${version}\r\nHost: localhost\r\n${version==='1.1'?'Connection: close\r\n':''}\r\n`));
  client.on('data',chunk=>data+=chunk);
  client.on('end',()=>{require('assert').strictEqual(dateReads,1);console.log(JSON.stringify([version,split,length,data]));client.end();server.close(next)});
 });
}
next();
"#,
    );
}

#[test]
fn http_header_validators_preserve_metadata_coercions_errors_and_byte_rules() {
    compare_node_stream_source(
        r#"
'use strict';
const http=require('http'),out=[],hooks=[];
function shape(fn){
 if(typeof fn!=='function')return typeof fn;
 let constructible;try{Reflect.construct(Object,[],fn);constructible=true}catch{constructible=false}
 const properties=Object.getOwnPropertyDescriptors(fn);
 return [fn.name,fn.length,Object.hasOwn(fn,'prototype'),constructible,Object.keys(fn),Object.fromEntries(['name','length','withoutStackTrace'].filter(k=>properties[k]).map(k=>[k,[properties[k].writable,properties[k].enumerable,properties[k].configurable]]))];
}
function invoke(tag,fn,args){
 hooks.length=0;
 try{const result=Reflect.apply(fn,undefined,args);out.push([tag,'return',typeof result,result===undefined,hooks.slice()])}
 catch(e){out.push([tag,'throw',e.name,e.code,e.message,hooks.slice()])}
}
for(const name of ['validateHeaderName','validateHeaderValue']){
 const fn=http[name];out.push([name,shape(fn),shape(fn.withoutStackTrace),fn===fn.withoutStackTrace]);
}
const names=[undefined,null,false,0,1,1n,Symbol('name'),'', 'valid-Name','x space','x\tname','x\x7fname','é','😀','\ud800',new String('boxed'),[],{}, {toString(){hooks.push('name-string');return 'bad name'}},{[Symbol.toPrimitive](hint){hooks.push(['name-hint',hint]);return 'bad name'}}];
const labels=[undefined,null,false,0,'','Custom label',Symbol('label'),{toString(){hooks.push('label-string');return 'Object label'}}];
for(let n=0;n<names.length;n++)for(let l=0;l<labels.length;l++)invoke(['name',n,l],http.validateHeaderName,[names[n],labels[l]]);
for(const [tag,value] of [['string-throw',{toString(){hooks.push('throw');throw new RangeError('hook failed')}}],['primitive-throw',{[Symbol.toPrimitive](hint){hooks.push(hint);throw new RangeError('primitive failed')}}]]){
 invoke(['name-hook',tag],http.validateHeaderName,[value]);
 invoke(['value-hook',tag],http.validateHeaderValue,['x',value]);
}
const values=[undefined,null,false,0,-0,1n,Symbol('value'),'', 'valid','\t','\r','\n','\0','\x7f','é','\u0100','😀','\ud800',new String('boxed'),[],{}, {toString(){hooks.push('value-string');return 'ok'}},{[Symbol.toPrimitive](hint){hooks.push(['value-hint',hint]);return 'ok'}}];
for(let v=0;v<values.length;v++)for(const lenient of [undefined,false,true,0,1,'',{},null])invoke(['value',v,typeof lenient,String(lenient)],http.validateHeaderValue,['x',values[v],lenient]);
for(let code=0;code<=255;code++)for(const lenient of [false,true])invoke(['byte',code,lenient],http.validateHeaderValue,['x',String.fromCharCode(code),lenient]);
for(let n=0;n<names.length;n++)for(const value of [undefined,'\r','ok'])invoke(['error-name',n,value],http.validateHeaderValue,[names[n],value]);
for(const name of ['validateHeaderName','validateHeaderValue'])for(const args of [[],['valid','ok'],['bad name','\r']])invoke(['unwrapped',name,args],http[name].withoutStackTrace,args);
console.log(JSON.stringify(out));
"#,
    );
}

#[test]
fn binary_http_response_views_match_the_node_oracle() {
    let source = r#"
const http = require('http');
const chunks = [Buffer.from([0,128,255,13,10]), new Uint8Array([9,1,254,8]).subarray(1,3)];
const server = http.Server((req,res) => { for (const chunk of chunks) res.write(chunk); res.write('ff','hex'); res.end(Buffer.from([0,255])); });
server.listen(0,'127.0.0.1',()=>http.get({host:'127.0.0.1',port:server.address().port},response=>{
  const body=[]; response.on('data',chunk=>body.push(chunk)); response.on('end',()=>{
    console.log(Buffer.concat(body).toString('hex'), Math.abs(Date.now()-Date.parse(response.headers.date)) < 5000, Object.getPrototypeOf(response.headers)===Object.prototype); server.close();
  });
}));
"#;
    let mut observations = Vec::new();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.args(["-e", source]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{executable}: {:?}",
            result.stderr
        );
        observations.push(result.stdout);
    }
    assert_eq!(observations[0], b"0080ff0d0a01feff00ff true true\n");
    assert_eq!(observations[0], observations[1]);
}

const HEADERS_AND_HOST_CLONE_MARKERS_MATCH_THE_NODE_ORACLE_SOURCE: &str = r#"
const {markAsUncloneable}=require('worker_threads');
const globals=['File','FormData','Headers','Request','Response'].map(name=>{const d=Object.getOwnPropertyDescriptor(globalThis,name);return [name,d.writable,d.enumerable,d.configurable,typeof globalThis[name]]});
const h=new Headers([['X-Test',' a '],['x-test','b'],['set-cookie','a=1'],['set-cookie','b=2']]);
const rows=[globals,[...h],h.get('x-test'),h.has('X-Test'),h.getSetCookie()];
h.delete('X-Test'); rows.push(h.has('x-test'));
for (const [name,args] of [['has',[]],['set',['x']],['append',['a b','c']],['append',['x','a\nb']],['get',[Symbol()]]]) {
  try { h[name](...args); } catch(e) { rows.push([e.name,e.message]); }
}
const target=Object.freeze({x:1}); const before=Reflect.ownKeys(target); markAsUncloneable(target); markAsUncloneable(target);
rows.push(JSON.stringify(before)===JSON.stringify(Reflect.ownKeys(target)));
try { structuredClone({target}); } catch(e) { rows.push([e instanceof DOMException,e.name,e.code,e.message]); }
const getterError=new Error('getter'); const input={get x(){throw getterError}};
try {structuredClone(input)} catch(e) {rows.push(e===getterError)}
let saved;try{structuredClone(target)}catch(e){saved=e}
try{structuredClone({get x(){throw saved}})}catch(e){rows.push(e===saved)}
const array=[1,2];markAsUncloneable(array);rows.push(structuredClone(array));
console.log(JSON.stringify(rows));
"#;

#[test]
fn headers_and_host_clone_markers_match_the_node_oracle() {
    let mut observations = Vec::new();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = Command::new(executable);
        command.args([
            "-e",
            HEADERS_AND_HOST_CLONE_MARKERS_MATCH_THE_NODE_ORACLE_SOURCE,
        ]);
        if executable != "node" {
            command.env(quench::shared_run::CHILD_RUNNER_ENV, "1");
        }
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{executable}: {:?}",
            result.stderr
        );
        observations.push(result.stdout);
    }
    assert_eq!(observations[0], observations[1]);
}

#[test]
fn native_http_status_reasons_preserve_mutable_map_coercion_errors_and_wire_bytes() {
    compare_node_stream_source(
        r#"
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

"#,
    );
}

#[test]
fn http_transfer_codings_match_node_default_error_order_and_wire_bytes() {
    compare_node_stream_source(
        r#"
const http=require('http'),net=require('net');
(async()=>{const rows=[];for(const [te,early] of [...['chunkedchunked','gzip','chunked, chunked','chunked, gzip','gzip, chunked','CHUNKED'].map(te=>[te,false]),['gzip',true]])await new Promise(resolve=>{
 const events=[];const s=http.createServer((req,res)=>{events.push('request');res.sendDate=false;if(early)res.end('early');req.on('data',b=>events.push('data:'+b));req.on('end',()=>{events.push('end');res.end('ok')})});
 s.listen(0,'127.0.0.1',()=>{let wire='';const c=net.connect(s.address().port,'127.0.0.1',()=>c.write('POST / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: '+te+'\r\nConnection: close\r\n\r\n1\r\nA\r\n0\r\n\r\n'));c.setEncoding('utf8');c.on('data',b=>wire+=b);c.on('end',()=>s.close(()=>{rows.push([te,early,events,wire.startsWith('HTTP/1.1 400')?wire:[wire.split('\r\n')[0],wire.split('\r\n\r\n')[1]]]);resolve()}));});
});console.log(JSON.stringify(rows))})();
"#,
    );
}

#[test]
fn native_protocol_constants_derive_from_configured_sdk_headers_and_preserve_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-protocol-constants.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn http_listening_derives_from_the_handle_and_close_cancels_pending_notification() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-http-listening-handle.js"),
        &[],
    );
}
