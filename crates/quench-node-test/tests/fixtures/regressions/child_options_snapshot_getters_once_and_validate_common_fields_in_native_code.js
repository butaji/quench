// timeout: 10
const cp=require('child_process'),assert=require('assert'),result=[];
for(const spawn of [cp.spawn,cp.spawnSync]){
 for(const [name,value] of [['cwd',1],['cwd',true],['cwd',[]],['detached',1],['detached','yes'],['uid','0'],['uid',1.5],['uid',2147483648],['gid',false],['gid',NaN],['shell',1],['shell',[]],['argv0',1],['argv0','bad\0arg'],['windowsHide','yes'],['windowsVerbatimArguments',1],['timeout',-1],['killSignal',true]]){
  try{spawn('quench-oracle-never-launched',[],{[name]:value});assert.fail('expected option rejection')}catch(error){result.push([name,error.name,error.code,error.message]);}
 }
}
for(const serialization of [null,42,Infinity,'unsupported'])try{cp.spawn(process.execPath,[],{serialization});assert.fail('expected serialization rejection')}catch(error){result.push(['serialization',error.name,error.code,error.message]);}
const trace=[],options={};for(const [name,value] of [['cwd',process.cwd()],['detached',false],['uid',process.getuid()],['gid',process.getgid()],['argv0','oracle'],['windowsHide',false],['timeout',0]])Object.defineProperty(options,name,{enumerable:true,get(){trace.push(name);return value}});
const sync=cp.spawnSync(process.execPath,['-e','0'],options);assert.strictEqual(sync.status,0);assert.deepStrictEqual(trace,['cwd','detached','uid','gid','argv0','windowsHide','timeout']);result.push(trace);
const hidden={get detached(){Object.defineProperty(this,'uid',{enumerable:false});return false}};Object.defineProperty(hidden,'uid',{enumerable:true,configurable:true,get(){throw new Error('hidden getter must not run')}});assert.strictEqual(cp.spawnSync(process.execPath,['-e','0'],hidden).status,0);
const marker={};assert.throws(()=>cp.spawnSync(process.execPath,[],{get cwd(){throw marker}}),error=>error===marker);
console.log(JSON.stringify(result));
