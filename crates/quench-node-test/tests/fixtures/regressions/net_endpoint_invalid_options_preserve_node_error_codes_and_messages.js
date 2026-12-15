// timeout: 10
const net=require('net'),assert=require('assert'),result=[];
for(const value of [false,true,{port:false},{port:true},{path:-1},{},{host:'localhost'}]) {
 try {net.createServer().listen(value);assert.fail('expected options rejection')}catch(error){result.push([error.name,error.code,error.message]);}
}
for(const value of [-1,NaN,Infinity,-Infinity,1.5,65536,'65536','']) {
 for(const connect of [false,true])try{if(connect)net.connect({port:value});else net.createServer().listen({port:value});assert.fail('expected port rejection')}catch(error){result.push([error.name,error.code,error.message]);}
}
console.log(JSON.stringify(result));
