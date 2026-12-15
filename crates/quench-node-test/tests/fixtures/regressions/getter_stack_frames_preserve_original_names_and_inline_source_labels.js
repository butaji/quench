const saved=Error.prepareStackTrace;Error.prepareStackTrace=(_,frames)=>frames.slice(0,2).map(f=>[f.getFunctionName(),f.getFileName()]);
const object={get x(){return new Error('getter').stack}},getter=Object.getOwnPropertyDescriptor(object,'x').get;Object.defineProperty(getter,'name',{value:'changed getter'});
function invoke(value){return value.x}try{console.log(JSON.stringify(invoke(object)))}finally{Error.prepareStackTrace=saved}
