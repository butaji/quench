// flags: --expose-internals --no-warnings
const {getConstructorName}=require('internal/test/binding').internalBinding('util'),{inspect}=require('node:util'),out=[];
function Alpha(){this.x=1}Object.defineProperty(Alpha,'name',{value:'Changed'});Alpha.prototype.constructor=null;
const a=new Alpha;out.push(getConstructorName(a));Object.setPrototypeOf(a,null);out.push(getConstructorName(a),inspect(a));
const bound=Alpha.bind(null);const b=new bound;Object.setPrototypeOf(b,null);out.push(getConstructorName(b));
function Beta(){}const reflected=Reflect.construct(Alpha,[],Beta);out.push(getConstructorName(reflected));Beta.prototype.constructor=null;out.push(getConstructorName(reflected));
const explicit={answer:42};function Returns(){return explicit};out.push(getConstructorName(new Returns));
const named={Computed:function(){this.y=2}};const c=new named.Computed;Object.setPrototypeOf(c,null);out.push(getConstructorName(c));
function Base(){}class Derived extends Base{}const d=new Derived;Derived.prototype.constructor=null;out.push(getConstructorName(d));
function Parent(){}const prototype=new Parent;Object.setPrototypeOf(prototype,null);out.push(getConstructorName(prototype));const child=Object.create(prototype);out.push(getConstructorName(prototype),getConstructorName(child));
console.log(JSON.stringify(out));
