// timeout: 5
const assert=require('assert'),{getEventListeners,listenerCount}=require('events'),result=[];
const c=new AbortController(),s=c.signal;
function first(){result.push('first')}function original(){result.push('old')}function replacement(){result.push('handler')}
s.addEventListener('abort',first);s.onabort=original;
const wrapper=getEventListeners(s,'abort')[1];
assert.notStrictEqual(wrapper,original);assert.strictEqual(wrapper.name,'eventHandler');assert.strictEqual(wrapper.handler,original);
s.addEventListener('abort',()=>result.push('last'));s.onabort=replacement;
assert.strictEqual(s.onabort,replacement);assert.strictEqual(getEventListeners(s,'abort')[1],wrapper);
assert.strictEqual(wrapper.handler,replacement);c.abort();
const d=new AbortController();d.signal.onabort={handleEvent(){result.push('must not call')}};
assert.strictEqual(typeof d.signal.onabort,'object');d.abort();
const inactive=new AbortController().signal;
for(const value of [null,original,null,{},replacement,replacement,null]){
 inactive.onabort=value;result.push(listenerCount(inactive,'abort'),getEventListeners(inactive,'abort').length);
}
console.log(JSON.stringify(result));
