const EE=require('events'),{getMaxListeners,setMaxListeners}=EE;const result=[];
const emitter=new EE(),target=new EventTarget(),signal=new AbortController().signal;
result.push(EE.defaultMaxListeners,emitter.getMaxListeners(),getMaxListeners(emitter),getMaxListeners(target),getMaxListeners(signal));
EE.defaultMaxListeners=7;
result.push(new EE().getMaxListeners(),getMaxListeners(new EventTarget()),getMaxListeners(target),getMaxListeners(new AbortController().signal));
result.push(emitter.setMaxListeners(Infinity)===emitter,String(getMaxListeners(emitter)));
result.push(setMaxListeners(3,emitter,target,signal)===undefined,getMaxListeners(emitter),getMaxListeners(target),getMaxListeners(signal));
setMaxListeners(5);result.push(EE.defaultMaxListeners,new EE().getMaxListeners(),getMaxListeners(new EventTarget()),getMaxListeners(new AbortController().signal));
const fake={getMaxListeners(){throw Error('must not delegate')},_maxListeners:13};result.push(getMaxListeners(fake));
const key=EE.kMaxEventTargetListeners;result.push(typeof key,Symbol.keyFor(key)===undefined,getMaxListeners({[key]:42}));
const marker={},branded={constructor:{[Symbol.for('nodejs.event_target')]:true}};setMaxListeners(9,branded);result.push(getMaxListeners(branded));
for(const value of [NaN,-1,-4294967297,undefined,null,'x',{},false,0n]){
 for(const action of [()=>emitter.setMaxListeners(value),()=>{EE.defaultMaxListeners=value}]){
  try{action();result.push('accepted')}catch(error){result.push([error.name,error.code,error.message])}
 }
}
for(const value of [undefined,null,1,{}]){try{getMaxListeners(value)}catch(error){result.push([error.name,error.code])}}
for(const name of ['defaultMaxListeners','kMaxEventTargetListeners','kMaxEventTargetListenersWarned']){
 const descriptor=Object.getOwnPropertyDescriptor(EE,name);result.push([name,descriptor.enumerable,descriptor.configurable,descriptor.writable??null]);
}
let gets=0,calls=[];const custom={get setMaxListeners(){gets++;return function(n){calls.push([this===custom,n])}}};setMaxListeners(11,custom);result.push(gets,calls);
const throws={get setMaxListeners(){throw marker}};try{setMaxListeners(11,throws)}catch(error){result.push(error===marker)}
for(const target of [Object.freeze(new EE()),Object.freeze(new EventTarget()),new Proxy(new EventTarget(),{set(){return false}})]){
 try{setMaxListeners(7,target);result.push('accepted')}catch(error){result.push(error.name)}
}

console.log(JSON.stringify(result));
