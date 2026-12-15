// timeout: 10
const cp=require('child_process'),assert=require('assert'),result=[];
assert.strictEqual(process.getgroups.name,'getgroups');assert.strictEqual(process.getgroups.length,0);result.push(process.getgroups());
const code='console.log(JSON.stringify([process.getuid(),process.getgid(),process.getgroups()]))';
const child=cp.spawnSync(process.execPath,['-e',code],{uid:process.getuid(),gid:process.getgid(),encoding:'utf8'});assert.strictEqual(child.status,0);assert.strictEqual(child.error,undefined);result.push(JSON.parse(child.stdout));
for(const [name,value] of [['uid',0],['gid',0]]){
 if(name==='uid'?process.getuid()===0:process.getgroups().includes(0))continue;
 assert.throws(()=>cp.spawn('true',[],{[name]:value}),error=>{result.push([error.name,error.code,error.errno,error.message,error.syscall,Object.keys(error)]);return error.code==='EPERM'});
 const failed=cp.spawnSync('true',[],{[name]:value});assert.strictEqual(failed.error.code,'EPERM');assert.strictEqual(failed.status,null);result.push([failed.error.code,failed.error.errno,failed.error.syscall,failed.pid]);
}
const session='const cp=require("child_process");const sid=Number(cp.spawnSync("ps",["-o","sid=","-p",String(process.pid)],{encoding:"utf8"}).stdout.trim());console.log(sid===process.pid)';
for(const detached of [false,true]){const child=cp.spawnSync(process.execPath,['-e',session],{detached,encoding:'utf8'});assert.strictEqual(child.status,0);assert.strictEqual(child.stdout.trim(),String(detached));result.push(child.stdout.trim());}
console.log(JSON.stringify(result));
