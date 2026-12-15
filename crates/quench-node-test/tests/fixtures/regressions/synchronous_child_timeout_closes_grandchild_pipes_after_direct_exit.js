// timeout: 10
const cp=require('child_process'),assert=require('assert');
const source='const cp=require("child_process");const child=cp.spawn("sleep",["5"],{stdio:["ignore","inherit","inherit"]});console.log(child.pid);child.unref();process.exit(0)';
const child=cp.spawnSync(process.execPath,['-e',source],{timeout:500});
const pid=Number(child.stdout.toString().trim());assert(pid>0);try{process.kill(pid,'SIGKILL')}catch(error){if(error.code!=='ESRCH')throw error;}
assert.strictEqual(child.error.code,'ETIMEDOUT');assert.strictEqual(child.status,0);assert.strictEqual(child.signal,null);console.log(JSON.stringify([child.error.code,child.status,child.signal]));
