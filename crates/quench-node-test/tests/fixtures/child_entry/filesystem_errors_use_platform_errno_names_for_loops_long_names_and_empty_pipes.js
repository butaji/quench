const fs=require('node:fs'),path=require('node:path'),out=[];
const directory={},loopPath=path.join(directory,'loop'),longPath=path.join(directory,'x'.repeat(300));
for(const file of [loopPath,longPath])for(const operation of [()=>fs.statSync(file),()=>fs.openSync(file,'r'),()=>fs.readFileSync(file,'utf8')]){{
 try{{operation();out.push('unexpected')}}catch(error){{out.push([error.name,error.code,error.errno,error.syscall,error.message.replaceAll(directory,'<directory>')]);}}
}}
const fd=fs.openSync(path.join(directory,'pipe'),fs.constants.O_RDWR|fs.constants.O_NONBLOCK);
try {{try{{fs.readSync(fd,Buffer.alloc(1),0,1,null)}}catch(error){{out.push([error.name,error.code,error.errno,error.syscall,error.message]);}}}}finally{{fs.closeSync(fd)}}
console.log(JSON.stringify(out));
