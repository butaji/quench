const fs=require('node:fs'),assert=require('node:assert'),fd=fs.openSync({},fs.constants.O_RDWR|fs.constants.O_NONBLOCK);
try {{
 const buffer=Buffer.alloc(1024*1024,90),count=fs.writeSync(fd,buffer);
 assert(count>0&&count<buffer.length);
 let failure;try{{fs.writeSync(fd,buffer)}}catch(error){{failure=error;}}
 assert.strictEqual(failure.code,'EAGAIN');assert.strictEqual(failure.syscall,'write');assert.strictEqual(failure.path,undefined);
 const result=Buffer.alloc(count);assert.strictEqual(fs.readSync(fd,result,0,count,null),count);assert(result.every(value=>value===90));
 console.log('partial',typeof count,failure.code,failure.syscall,result.length===count);
}}finally{{fs.closeSync(fd)}}
