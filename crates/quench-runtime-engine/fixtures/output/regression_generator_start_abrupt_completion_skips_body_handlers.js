// forms: Specialized, Unspecialized, BinaryRoundTrip
var log=[], reason={token:7};
function* source(){try {log.push('body');yield 11;}catch(e){log.push('catch');return e;}finally{log.push('finally');}}
var g=source();$262.gc();try {g.throw(reason);print(false);}catch(e){print(e===reason);}print(log.length===0);print(g.next().done===true);
var g=source(), result=g.return(19);print(result.done===true && result.value===19);print(log.length===0);print(g.next().value===undefined);
var g=source();print(g.next().value===11);print(g.throw(reason).value===reason);print(log.join('|')==='body|catch|finally');
var params=0;function* defaults(x=(params++,23)){try{yield x;}finally{log.push('unexpected');}}
var g=defaults();print(params===1);try{g.throw(reason);}catch(e){print(e===reason);}print(log.includes('unexpected')===false);
var delegated=(function*(){yield* source();})();try{delegated.throw(reason);print(false);}catch(e){print(e===reason);}print(delegated.next().done===true);
async function check(){
 var effects=[];async function* asyncSource(){try{effects.push('body');yield 31;}catch(e){effects.push('catch');return e;}finally{effects.push('finally');}}
 var g=asyncSource();$262.gc();try{await g.throw(reason);print(false);}catch(e){print(e===reason);}print(effects.length===0);print((await g.next()).done===true);
 var g=asyncSource();var result=await g.return(Promise.resolve(37));print(result.done===true && result.value===37);print(effects.length===0);
 var g=asyncSource();print((await g.next()).value===31);print((await g.throw(reason)).value===reason);print(effects.join('|')==='body|catch|finally');
}
check();

// repeat: 22 true
