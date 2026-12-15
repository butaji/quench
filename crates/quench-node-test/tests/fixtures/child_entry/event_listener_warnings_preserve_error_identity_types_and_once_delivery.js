const EE=require('events');const result=[],warnings=[];
const supplied=new Error('supplied');supplied.tag=7;
const emitter=new EE();emitter.setMaxListeners(1);const type=Symbol('event');
process.on('warning',warning=>{
 if(warning===supplied){warnings.push(['supplied',warning.tag]);return}
 warnings.push([warning.name,warning.emitter===emitter,warning.type===type,warning.count,warning.message]);
});
const OriginalError=globalThis.Error;globalThis.Error=class Replacement{};process.emitWarning(supplied);globalThis.Error=OriginalError;
emitter.on(type,()=>{});emitter.on(type,()=>{});result.push(emitter._events[type].warned);
emitter.on(type,()=>{});result.push(emitter._events[type].warned,warnings.length);
setImmediate(()=>{result.push(warnings);console.log(JSON.stringify(result))});
