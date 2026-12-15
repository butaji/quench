let calls=0;Error.prepareStackTrace=(_,frames)=>frames.slice(0,2);
function Original(){return new Error};const error=Original();Object.defineProperty(Original,'name',{value:'Changed'});
const sites=error.stack,out=[sites[0].getFunctionName()];
Object.defineProperty(Original,'name',{value:'Later'});out.push(sites[0].getFunctionName(),sites[0].toString());
Object.defineProperty(Original,'name',{value:'\ud800'});out.push(sites[0].getFunctionName());
Object.defineProperty(Original,'name',{get(){calls++;throw Error('name getter')}});out.push(sites[0].getFunctionName(),sites[1].getFunctionName()===null,calls);
Object.defineProperty(Original,'name',{value:'\0Public'});out.push(sites[0].getFunctionName());
Object.defineProperty(Original,'name',{value:''});out.push(sites[0].getFunctionName()===null);
console.log(JSON.stringify(out));
