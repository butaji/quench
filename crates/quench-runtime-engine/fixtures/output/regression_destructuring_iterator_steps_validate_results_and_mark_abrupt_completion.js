// forms: Specialized, Unspecialized, BinaryRoundTrip
var cases=[['array-spread',v=>[...v]],['call-spread',v=>(()=>{})(...v)],['for-of',v=>{for(var x of v){}}],['destructure',v=>{var [a]=v;}],['rest',v=>{var [...a]=v;}],['array-from',v=>Array.from(v)],['map',v=>new Map(v)],['set',v=>new Set(v)],['weak-map',v=>new WeakMap(v)],['weak-set',v=>new WeakSet(v)],['typed-array',v=>new Int8Array(v)],['typed-from',v=>Int8Array.from(v)],['yield-star',v=>{var g=(function*(){yield* v;})();g.next();}]];
for(var entry of cases){var iterable={[Symbol.iterator](){return {next(){return 1;}};}};try {entry[1](iterable);print(entry[0]+':no-error');}catch(e){print(entry[0]+':'+(e instanceof TypeError));}}
var patterns=[
 value=>{var [x]=value;},value=>{let [x]=value;},value=>{const [x]=value;},
 value=>{var x;[x]=value;},value=>(function([x]){})(value),value=>{try{throw value;}catch([x]){}},
 value=>{for(var [x] of [value]){}},value=>(([x])=>{})(value),value=>(function*([x]){})(value)
];
for(var bad of [null,undefined,1,true,'a',Symbol.iterator]){
 for(var apply of patterns.slice(0,9)){var closed=0;var iterable={[Symbol.iterator](){return {next(){return bad;},return(){closed++;return {};}};}};try {apply(iterable);print(false);}catch(e){print(e instanceof TypeError && closed===0);}}
}
var variants=[value=>{var [x]=value;},value=>{var [...x]=value;},value=>{var x;[x]=value;},value=>{var x;[...x]=value;}];
for(var apply of variants){for(var phase of ['next','done','value']){var closed=0, reason={};var iterable={[Symbol.iterator](){return {next(){if(phase==='next')throw reason;return {get done(){if(phase==='done')throw reason;return false;},get value(){if(phase==='value')throw reason;$262.gc();return 1;}};},return(){closed++;throw 'close';}};}};try{apply(iterable);print(false);}catch(e){print(e===reason && closed===0);}}}
var closed=0, reason={}, iterator={[Symbol.iterator](){return this;},next(){return {done:false,value:undefined};},return(){closed++;return {};}};
try {var [x=(()=>{throw reason;})()]=iterator;}catch(e){print(e===reason && closed===1);}
var log=[], count=0, iterable={[Symbol.iterator](){return this;},get next(){log.push('next');return function(){count++;return {done:count>2,value:count};};},return(){log.push('return');return {};}};
var [a,b]=iterable; print(a===1 && b===2 && log.join('|')==='next|return');

// expect: array-spread:true
// expect: call-spread:true
// expect: for-of:true
// expect: destructure:true
// expect: rest:true
// expect: array-from:true
// expect: map:true
// expect: set:true
// expect: weak-map:true
// expect: weak-set:true
// expect: typed-array:true
// expect: typed-from:true
// expect: yield-star:true
// repeat: 68 true
