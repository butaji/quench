const assert=require('assert');const limit=require('buffer').constants.MAX_STRING_LENGTH;const out=[];
for(const count of [-0.5,-0,NaN,undefined,0,1,2]){out.push([String(count),'xy'.repeat(count)]);}
assert.strictEqual('x'.repeat(limit).length,limit);
assert.strictEqual('x'.repeat(70000000).repeat(2).length,140000000);
for(const input of ['x','xy','日']){const count=Math.floor(limit/input.length)+1;try{input.repeat(count);out.push('accepted');}catch(e){out.push([e.name,e.message]);}}
for(const count of [-1,-1.5,Infinity,-Infinity]){try{'x'.repeat(count);out.push('accepted');}catch(e){out.push([e.name,e.message]);}}
const order=[];const receiver={toString(){order.push('receiver');return 'xy';}};const count={valueOf(){order.push('count');return -0.5;}};out.push([String.prototype.repeat.call(receiver,count),order]);
console.log(JSON.stringify(out));
