const assert=require('node:assert'),{Worker}=require('node:worker_threads');
assert.throws(()=>new Worker('',{eval:true,execArgv:['--expose-gc']}),e=>e.code==='ERR_WORKER_INVALID_EXEC_ARGV');
const worker=new Worker('',{eval:true,execArgv:['--expose-internals']});
worker.terminate();
console.log('worker execArgv flags: ok');
