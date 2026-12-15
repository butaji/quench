// timeout: 5
const {Stream,Readable}=require('stream');
const observations=[];
for(const modern of [false,true])for(const event of ['end','close']){
 const source=modern?new Readable({read(){}}):new Stream();source.readable=true;
 const destination=new Stream();destination.writable=true;destination.write=()=>true;
 const calls=[];destination.end=()=>calls.push('end');destination.destroy=()=>calls.push('destroy');
 source.pipe(destination);const before=[source.listeners('end').length,source.listeners('close').length];
 source.emit(event);source.emit('close');
 observations.push([modern,event,calls,before,source.listeners('end').length,source.listeners('close').length]);
}
for(const event of ['end','close']){
 const source=new Stream(),destination=new Stream(),marker={event};let calls=0;
 source.readable=true;destination.writable=true;destination.write=()=>true;
 destination.end=destination.destroy=()=>{calls++;throw marker};source.pipe(destination);
 let same=false;try{source.emit(event)}catch(error){same=error===marker}
 source.emit('close');observations.push([event,same,calls,source.listeners('close').length]);
}
let gets=0;const source=new Stream(),destination=new Stream();source.readable=true;destination.writable=true;
 destination._isStdio=true;destination.write=()=>true;destination.end=destination.destroy=()=>{throw Error('stdio completion')};
 source.pipe(destination,{get end(){gets++;return true}});source.emit('end');source.emit('close');
observations.push([gets,process.stdout._isStdio,process.stderr._isStdio]);
console.log(JSON.stringify(observations));
