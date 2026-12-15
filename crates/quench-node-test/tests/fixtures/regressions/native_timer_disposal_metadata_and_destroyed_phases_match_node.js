'use strict';
const assert=require('assert'),out=[],rows=[];
for(const [kind,handle] of [['Timeout',setTimeout(()=>assert.fail('disposed timeout fired'),10000)],['Interval',setInterval(()=>assert.fail('disposed interval fired'),10000)],['Immediate',setImmediate(()=>assert.fail('disposed immediate fired'))]]){
 const proto=Object.getPrototypeOf(handle);
 for(const key of ['close',Symbol.dispose]){const d=Object.getOwnPropertyDescriptor(proto,key);out.push([kind,String(key),d?[d.value.name,d.value.length,d.writable,d.enumerable,d.configurable]:null]);}
 out.push([kind,'live',handle._destroyed,handle.hasRef()]);
 out.push([kind,'dispose',handle[Symbol.dispose](),handle._destroyed,handle.hasRef()]);
 if(kind!=='Immediate')out.push([kind,'close',handle.close()===handle,handle._destroyed,handle.hasRef()]);
 handle[Symbol.dispose]();
}
const timeout=setTimeout(function(){rows.push(['timeout','during',this===timeout,this._destroyed,this.hasRef()]);process.nextTick(()=>rows.push(['timeout','after',timeout._destroyed,timeout.hasRef()]));},1);
const interval=setInterval(function(){rows.push(['interval','during',this===interval,this._destroyed,this.hasRef()]);assert.strictEqual(this.close(),this);rows.push(['interval','after',this._destroyed,this.hasRef()]);},1);
const immediate=setImmediate(function(){rows.push(['immediate','during',this===immediate,this._destroyed,this.hasRef()]);});
process.on('exit',()=>{rows.sort((a,b)=>JSON.stringify(a).localeCompare(JSON.stringify(b)));out.push(rows);console.log(JSON.stringify(out));});
