// timeout: 10
const assert=require('assert'),cp=require('child_process'),result=[];
const method=cp.ChildProcess.prototype[Symbol.dispose],descriptor=Object.getOwnPropertyDescriptor(cp.ChildProcess.prototype,Symbol.dispose),events=[];
result.push([method.name,method.length,Object.hasOwn(method,'prototype'),descriptor.writable,descriptor.enumerable,descriptor.configurable]);
const receiver={get killed(){events.push('killed');return false},get kill(){events.push('kill');return function(){events.push(this===receiver)}}};assert.strictEqual(method.call(receiver),undefined);result.push(events);
const marker={};assert.throws(()=>method.call({killed:false,kill(){throw marker}}),error=>error===marker);assert.strictEqual(method.call({killed:1,get kill(){throw marker}}),undefined);
for(const run of [cp.execSync,cp.execFileSync])try{run(process.execPath,{shell:'invalid\0shell'});assert.fail('expected shell rejection')}catch(error){result.push([error.name,error.code]);assert.strictEqual(error.code,'ERR_INVALID_ARG_VALUE');}
assert.strictEqual(cp.execSync('printf shell',{encoding:'utf8'}),'shell');assert.strictEqual(cp.execFileSync('printf',['direct'],{encoding:'utf8'}),'direct');
const child=cp.spawn('sleep',['5']);child.on('exit',(code,signal)=>{assert.strictEqual(code,null);assert.strictEqual(signal,'SIGTERM');console.log(JSON.stringify(result))});assert.strictEqual(child[Symbol.dispose](),undefined);assert.strictEqual(child.killed,true);assert.strictEqual(child[Symbol.dispose](),undefined);
