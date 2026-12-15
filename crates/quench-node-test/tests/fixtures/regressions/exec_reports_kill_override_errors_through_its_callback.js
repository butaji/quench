// flags: --expose-internals
// timeout: 5
const cp=require('child_process');
const internal=require('internal/child_process');
console.log(internal.ChildProcess===cp.ChildProcess);
const marker=new Error('kill override');
const kill=cp.ChildProcess.prototype.kill;
cp.ChildProcess.prototype.kill=function(...args){kill.apply(this,args);throw marker;};
const command=`"${process.execPath}" -e 'console.log("output");setInterval(()=>{},1000)'`;
const child=cp.exec(command,{maxBuffer:0,killSignal:'SIGKILL'},(error,out,err)=>{
  console.log(error===marker,error.message,out==='',err==='',child.killed,child instanceof cp.ChildProcess,error.cmd===command);
});
