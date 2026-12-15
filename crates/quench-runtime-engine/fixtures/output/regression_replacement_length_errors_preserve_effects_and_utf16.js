// forms: Specialized, Unspecialized, BinaryRoundTrip
var large='x'.repeat(1<<20), template='$1'.repeat(1<<15);
function throwsRange(action){try{action();return false;}catch(error){return error instanceof RangeError;}}
print(throwsRange(()=>large.replace(/(.+)/g,template)));
print(throwsRange(()=>large.replaceAll(/(.+)/g,template)));
print(throwsRange(()=>large.replace(large,'$&'.repeat(1<<15))));
print(throwsRange(()=>large.replaceAll(large,'$&'.repeat(1<<15))));
var events=[],reason={},groups={get end(){events.push('get');$262.gc();throw reason;}}, rx={flags:'',exec(){return {0:large,1:large,length:2,index:0,groups};}};
try{RegExp.prototype[Symbol.replace].call(rx,large,template+'$<end>');print(false);}catch(error){print(error===reason && events.join()==='get');}
var count=0;
print(throwsRange(()=>'x'.repeat(600).replace(/x/g,()=>{count++;return large;})));
print(count===600);
print('abc'.replace(/(b)/,'$1|$01|$10|$2|$&|$`|$\'|$$')==='ab|b|b0|$2|b|a|c|$c');
print('abc'.replace(/(?<letter>b)/,'$<letter>|$<missing>|$<unterminated')==='ab||$<unterminatedc');
print('ab'.replaceAll('','$&|')==='|a|b|');
print('abc'.replace('b','$`-$&-$\'')==='aa-b-cc');
print('abc'.replaceAll('b',()=>({toString(){$262.gc();return '\ud800';}}))==='a\ud800c');
print('\ud800|\udc00'.replace(/\|/,'$`$$$\'')==='\ud800\ud800$\udc00\udc00');
var calls=0;
print('abc'.replace(/b/g,(value,index,input)=>{calls++;$262.gc();return value+index+input;})==='ab1abcc' && calls===1);
var namedGets=0,ng={get z(){namedGets++;$262.gc();return '\ud800';}}, custom={flags:'',exec(){return {0:'b',length:1,index:1,groups:ng};}};
print(RegExp.prototype[Symbol.replace].call(custom,'abc','$<z>$<z>')==='a\ud800\ud800c' && namedGets===2);

// repeat: 15 true
