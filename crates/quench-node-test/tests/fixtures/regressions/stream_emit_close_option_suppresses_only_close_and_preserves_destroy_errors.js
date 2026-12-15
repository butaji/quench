const stream=require('stream'),assert=require('assert'),result=[];
(async()=>{
for(const name of ['Readable','Writable','Duplex'])for(const emitClose of [true,false])await new Promise((resolve,reject)=>{
 const marker=new Error('destroy marker'),trace=[],value=new stream[name]({emitClose,read(){},write(chunk,encoding,callback){callback()}});
 value.on('error',error=>{assert.strictEqual(error,marker);trace.push('error')});value.on('close',()=>trace.push('close'));
 value.destroy(marker);trace.push('returned');setImmediate(()=>setImmediate(()=>{try{assert.deepStrictEqual(trace,emitClose?['returned','error','close']:['returned','error']);result.push([name,emitClose,trace,value.closed,value._readableState?.closeEmitted,value._writableState?.closeEmitted]);resolve()}catch(error){reject(error)}}));
});
console.log(JSON.stringify(result));
})().catch(error=>{console.error(error);process.exitCode=1});
