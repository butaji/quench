const tls=require('tls');const socket=tls.connect({{port:{port},host:'127.0.0.1'}});
socket.on('secureConnect',()=>{{console.log('unexpected secure');socket.end()}});socket.on('error',e=>console.log(JSON.stringify([e.name,e.code,e.message])));socket.on('close',()=>console.log('closed'));
