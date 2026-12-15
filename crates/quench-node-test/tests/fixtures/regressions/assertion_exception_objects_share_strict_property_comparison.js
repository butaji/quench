// timeout: 5
const assert=require('assert');
function check(actual,expected){
  try{assert.throws(()=>{throw actual},expected);console.log('match')}
  catch(error){console.log(error.name,error.code,error.operator,error.actual===actual,error.expected===expected)}
}
check({message:'hello'},{message:/ell/});
check({message:'actual'},{message:'expected'});
check({nested:{a:1,b:2}},{nested:{a:1}});
check({value:undefined},{value:undefined});
check({},{value:undefined});
check(undefined,{value:undefined});
check({value:3},{value:/3/});
check({value:new Number(3)},{value:3});
const actual={};actual.value={next:actual};const expected={};expected.value={next:expected};check(actual,expected);
const events=[];
const a=new Proxy({value:'hello'},{get(target,key){events.push('get:'+String(key));return target[key]},has(target,key){events.push('has:'+String(key));return key in target}});
const e={get value(){events.push('expected');return 'hello'}};
check(a,e);console.log(JSON.stringify(events));
