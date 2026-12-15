const net=require('net');const output=[];function listener(){}
for(const args of [[],[listener],[{},listener],[null,listener],[undefined,listener]]){const server=net.createServer(...args);output.push([server instanceof net.Server,server.listeners('connection').length,server.listeners('connection')[0]===listener]);}
output.push([net.createServer.name,net.createServer.length]);console.log(JSON.stringify(output));
