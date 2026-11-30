//! Node child-process conformance tests: os facts.

use super::*;

#[cfg(target_os = "linux")]
#[test]
fn os_cpus_reports_online_linux_facts_and_millisecond_times() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),fs=require('node:fs'),os=require('node:os');
function snapshot(){return fs.readFileSync('/proc/stat','utf8').split('\n').filter(s=>/^cpu\d+ /.test(s)).map(s=>s.trim().split(/\s+/).slice(1).map(Number))}
const before=snapshot(),cpus=os.cpus(),after=snapshot();
assert.strictEqual(os.cpus.name,'cpus');assert.strictEqual(os.cpus.length,0);
assert.strictEqual(cpus.length,before.length);assert(Array.isArray(new os.cpus()));
for(let i=0;i<cpus.length;i++){
 const cpu=cpus[i];assert.deepStrictEqual(Object.keys(cpu),['model','speed','times']);
 assert.strictEqual(typeof cpu.model,'string');assert(Number.isInteger(cpu.speed)&&cpu.speed>=0);
 const keys=['user','nice','sys','idle','irq'],indices=[0,1,2,3,5];
 assert.deepStrictEqual(Object.keys(cpu.times),keys);
 for(let j=0;j<keys.length;j++){const value=cpu.times[keys[j]],index=indices[j];assert(Number.isInteger(value));assert(value>=before[i][index]*10&&value<=after[i][index]*10)}
}

console.log(JSON.stringify([cpus.length,cpus.map(cpu=>cpu.model)]));
"#,
    );
}

#[cfg(unix)]
#[test]
fn os_tmpdir_uses_live_nonempty_environment_precedence_and_removes_one_slash() {
    compare_node_stream_source(
        r#"
const os=require('node:os'),out=[];
for(const values of [[undefined,undefined,undefined],['','/tmp-value','/temp-value'],['','','/temp-value'],['','',''],['a///','b','c'],['/','b','c'],['//','b','c'],['a\\','b','c'],['relative/','b','c'],['😀///','b','c']]){
 for(const [i,key] of ['TMPDIR','TMP','TEMP'].entries()){if(values[i]===undefined)delete process.env[key];else process.env[key]=values[i]}
 out.push(os.tmpdir());
}
const environment=process.env;process.env={TMPDIR:'/replacement'};
try{out.push(os.tmpdir())}finally{process.env=environment}
process.env.TMPDIR='';process.env.TMP='';process.env.TEMP='';process.env.TEMPDIR='/ignored';out.push(os.tmpdir());
console.log(JSON.stringify(out));
"#,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn os_load_and_uptime_use_kernel_data_and_return_fresh_results() {
    compare_node_stream_source(
        r#"
const assert=require('node:assert'),os=require('node:os'),fs=require('node:fs');
const before=Number(fs.readFileSync('/proc/uptime','utf8').split(' ')[0]),actual=os.uptime(),after=Number(fs.readFileSync('/proc/uptime','utf8').split(' ')[0]);assert(actual>=before&&actual<=after);
const first=os.loadavg();assert(Array.isArray(first)&&first.length===3&&first.every(x=>typeof x==='number'&&Number.isFinite(x)&&x>=0));
first.fill(-1);const current=os.loadavg();assert(current.every(x=>x>=0));assert.notStrictEqual(first,current);
const kernel=fs.readFileSync('/proc/loadavg','utf8').trim().split(/\s+/).slice(0,3).map(Number);
assert(current.every((x,i)=>Math.abs(x-kernel[i])<1));
console.log('live os facts');
"#,
    );
}
