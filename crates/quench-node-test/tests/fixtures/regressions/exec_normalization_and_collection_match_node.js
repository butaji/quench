// timeout: 5
// tempdir
const cp=require('child_process');
const inspect=require('util').inspect;
for(const text of [...Array.from({length:256},(_,i)=>String.fromCharCode(i)),"a'b",'a\'"b','a\'"`b','a\'"${b}', '\ud800x\udfff', '\ud83d\ude00']) console.log(JSON.stringify(inspect(text)));
const original=cp.execFile;
const callback=()=>{};
const marker={};
cp.execFile=function(command,options,cb){
  console.log(JSON.stringify([this===cp,command,Object.getPrototypeOf(options)===null,Object.keys(options),options.shell,cb===callback]));
  return marker;
};
for(const options of [undefined,null,false,1,'x',{shell:false},{shell:'/bin/sh'},callback]) {
  console.log(cp.exec('printf hello',options,callback)===marker);
}
const options={shell:false}; cp.exec('printf hello',options,callback); console.log(options.shell===false);
for(const command of [undefined,null,1,{},'a\0b']) {
  try{cp.exec(command)}catch(error){console.log(JSON.stringify([error.name,error.code,error.message]))}
}
cp.execFile=original;
const results=[];
function record(name,error,out,err){
  results.push([name,error?[error.name,error.code,error.signal??null,error.killed??null]:null,typeof out,Buffer.isBuffer(out)?out.toString('hex'):out,typeof err,Buffer.isBuffer(err)?err.toString('hex'):err]);
  if(results.length===5)console.log(JSON.stringify(results.sort((a,b)=>a[0].localeCompare(b[0]))));
}
cp.exec('printf out; printf err >&2',(e,o,s)=>record('text',e,o,s));
cp.exec('printf out',{encoding:null},(e,o,s)=>record('bytes',e,o,s));
cp.exec('printf failure >&2; exit 3',(e,o,s)=>record('failure',e,o,s));
cp.exec('printf abcdef',{maxBuffer:3},(e,o,s)=>record('limit',e,o,s));
cp.exec('sleep 1',{timeout:20},(e,o,s)=>record('timeout',e,o,s));
