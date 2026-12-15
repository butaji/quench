const socket=require('net').createConnection({{host:'127.0.0.1',port:{port}}});const result=[];
socket.on('connect',()=>{{result.push('connect');socket.write('x')}});
socket.on('error',error=>result.push([error.name,error.message,error.code,error.errno,error.syscall]));
socket.on('close',hadError=>{{result.push(['close',hadError]);console.log(JSON.stringify(result))}});
