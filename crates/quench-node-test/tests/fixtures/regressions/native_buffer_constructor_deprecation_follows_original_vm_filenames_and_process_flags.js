'use strict';
const {spawnSync}=require('child_process'),out=[];
for(const filename of ['/a/node_modules/x.js','/a/node_modules/pkg/node_modules/x.js','/a.js','/node_modules/b.js','c:\\a\\node_modules\\b.js','c:\\a.js','node_modules']){
 for(const pending of [false,true]){
  const source=`const vm=require('vm'),warnings=[];process.emitWarning=function(message,type,code){warnings.push([this===process,message,type,code]);};vm.runInNewContext('Buffer(2);new Buffer(2)',{Buffer},{filename:${JSON.stringify(filename)}});console.log(JSON.stringify(warnings));`;
  const result=spawnSync(process.execPath,[...(pending?['--pending-deprecation']:[]),'-e',source],{encoding:'utf8'});
  out.push([filename,pending,result.status,result.signal,result.stdout,result.stderr]);
 }
}
console.log(JSON.stringify(out));
