const result=[];
for(const constructor of [Number,String]){
 const descriptor=Object.getOwnPropertyDescriptor(constructor,'name');
 result.push([constructor.name,constructor.prototype.constructor===constructor,descriptor.value,descriptor.writable,descriptor.enumerable,descriptor.configurable]);
}
result.push((42).constructor.name,'value'.constructor.name,new Number(1).constructor.name,new String('x').constructor.name);
console.log(JSON.stringify(result));
