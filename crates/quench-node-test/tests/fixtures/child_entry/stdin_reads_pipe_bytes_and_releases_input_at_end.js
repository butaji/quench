const pieces=[];let buffers=true;const stream=process.stdin;
console.log('identity',stream===process.stdin,stream.fd,stream.readable,typeof stream.resume,typeof stream.pause);
stream.on('data',chunk=>{buffers&&=Buffer.isBuffer(chunk);pieces.push(chunk)});
stream.on('end',()=>console.log('input',buffers,Buffer.concat(pieces).toString('utf8')));