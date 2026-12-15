const result=[],warnings=[];let thrown;
process.on('warning',warning=>warnings.push([warning.name,warning.message,warning.code??null,warning.detail??null]));
const supplied=new Error('deferred');supplied.name='DeprecationWarning';
process.on('uncaughtException',error=>{result.push(['thrown',error===supplied]);process.throwDeprecation=false});
for(const [warning,type,code] of [[undefined,undefined,undefined],[{},undefined,undefined],['x',null,undefined],['x',1,undefined],['x',[],undefined],['x','Warning',3],[new Error('x'),'Warning',3],['x',{type:3},undefined]]){
 try{process.emitWarning(warning,type,code);result.push('accepted')}catch(error){result.push([error.name,error.code,error.message])}
}
const getters=[];process.emitWarning('object',{get ctor(){getters.push('ctor')},get code(){getters.push('code');return 'CODE'},get detail(){getters.push('detail');return 'detail'},get type(){getters.push('type');return 'Custom'}});
result.push(getters);
process.emitWarning('function',function CustomName(){});
process.emitWarning('empty',{type:''});
process.noDeprecation=true;process.emitWarning('ignored','DeprecationWarning',1);process.emitWarning(supplied);process.noDeprecation=false;
process.throwDeprecation=true;process.emitWarning(supplied);result.push(['sync',warnings.length]);
setImmediate(()=>{result.push(warnings);console.log(JSON.stringify(result))});
