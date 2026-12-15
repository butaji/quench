// timeout: 5
// tempdir
const cp=require('child_process');
const {promisify}=require('util');
for(const original of [cp.exec,cp.execFile]) {
  const descriptor=Object.getOwnPropertyDescriptor(original,promisify.custom);
  const fn=promisify(original);
  console.log(JSON.stringify([fn===descriptor.value,fn===promisify(original),fn.name,fn.length,Object.hasOwn(fn,'prototype'),descriptor.writable,descriptor.enumerable,descriptor.configurable]));
  for(const signal of [{},()=>{}]) {
    try{fn('printf hello',{signal})}catch(error){console.log(error.name,error.code)}
  }
}
const exec=promisify(cp.exec), execFile=promisify(cp.execFile);
Promise.withResolvers=()=>{throw new Error('replaced public capability factory')};
const results=[];
function record(name,promise) {
  console.log(name,typeof promise.child.pid);
  promise.then(({stdout,stderr})=>{
    results.push([name,null,stdout,stderr]);finish();
  },error=>{
    results.push([name,[error.name,error.code,Object.hasOwn(error,'stdout'),Object.hasOwn(error,'stderr')],error.stdout,error.stderr]);finish();
  });
}
function finish(){if(results.length===3)console.log(JSON.stringify(results.sort((a,b)=>a[0].localeCompare(b[0]))));}
record('exec',exec('printf out; printf err >&2'));
record('file',execFile(process.execPath,['-e','process.stdout.write("file")']));
record('failure',exec('printf failure >&2; exit 3'));
