const {Console}=require('console'),EE=require('events');const result=[];
const marker={},overflow=new RangeError('Maximum call stack size exceeded');
for(const ignoreErrors of [undefined,true,false,0,null]){
 const stream=new EE();let writes=[];
 stream.write=function(text,callback){writes.push([text,typeof callback,this.listenerCount('error')]);throw marker};
 const console=new Console({stdout:stream,stderr:stream,ignoreErrors});
 let thrown=false;try{console.log('value')}catch(error){thrown=error===marker}
 result.push([console._ignoreErrors,writes,thrown,stream.listenerCount('error'),Object.getOwnPropertyDescriptor(console,'_ignoreErrors').enumerable]);
}
const stream=new EE();stream.write=()=>{throw overflow};const logger=new Console({stdout:stream});
try{logger.warn('overflow')}catch(error){result.push(['overflow',error===overflow,stream.listenerCount('error')])}
const asyncStream=new EE();asyncStream._writableState={errorEmitted:false};
asyncStream.write=function(text,callback){result.push(['write',text,this.listenerCount('error')]);process.nextTick(()=>{callback(marker);result.push(['before-error',this.listenerCount('error')]);this.emit('error',marker);this._writableState.errorEmitted=true;result.push(['after-error',this.listenerCount('error')])});return true};
new Console({stdout:asyncStream}).log('async');result.push(['after-log',asyncStream.listenerCount('error')]);
setImmediate(()=>{console.log(JSON.stringify(result))});
