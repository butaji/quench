// flags: --expose-internals --no-warnings
// timeout: 5
"use strict";
const internal=require('internal/timers'),hooks=require('async_hooks'),out=[],phases=[];
out.push(internal===require('internal/timers'),internal.TIMEOUT_MAX,internal.setUnrefTimeout.name,internal.setUnrefTimeout.length,Object.hasOwn(internal.setUnrefTimeout,'prototype'));
const hook=hooks.createHook({init(id,type,trigger,resource){if(type==='Timeout')phases.push([type,resource.hasRef()]);}}).enable();
const t=internal.setUnrefTimeout(function(){out.push(['internal',this===t,arguments.length,this.hasRef()]);},1,'ignored');
require('timers/promises').setTimeout(1,'value',{ref:false}).then(value=>out.push(['promise',value]));
setTimeout(()=>{hook.disable();out.push(phases);console.log(JSON.stringify(out));},30);
