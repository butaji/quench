// flags: --expose-internals --no-warnings
const {getConstructorName}=require('internal/test/binding').internalBinding('util'),out=[];let calls=0;
for(const mode of ['empty','number','deleted','accessor','inherited']){
 function F(){};const value=new F;Object.setPrototypeOf(value,null);
 if(mode==='deleted')delete F.name;
 else if(mode==='accessor')Object.defineProperty(F,'name',{get(){calls++;throw Error('name getter')}});
 else if(mode==='inherited'){delete F.name;Object.setPrototypeOf(F,{name:'Inherited'})}
 else Object.defineProperty(F,'name',{value:mode==='empty'?'':17});
 out.push(getConstructorName(value));
 const child=Object.create({constructor:F});out.push(getConstructorName(child));
}
out.push(calls);console.log(JSON.stringify(out));
