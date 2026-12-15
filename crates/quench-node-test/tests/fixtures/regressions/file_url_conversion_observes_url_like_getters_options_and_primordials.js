const {fileURLToPath}=require('node:url'),assert=require('node:assert'),fs=require('node:fs'),out=[];
function result(f){try{return ['value',f()]}catch(e){return ['error',e.name,e.code??null,e.message]}}
for(const input of [undefined,null,1,true,{},[],Symbol('x')])out.push(result(()=>fileURLToPath(input)));
for(const input of ['file:///tmp/a%20b','file://localhost/tmp/a','file://host/tmp','https://example.org/','file:///a%2fb','file:///a%5cb','file:///%FF','file:///%ZZ','file:///C:/foo','file://xn--bcher-kva/share'])for(const windows of [false,true,null])out.push([input,windows,result(()=>fileURLToPath(input,{windows}))]);
for(const input of [new URL('file:///a%2Fb'),{href:'file:///',protocol:'file:',hostname:'',pathname:'/a%2Fb'}])assert.throws(()=>fileURLToPath(input),e=>{assert.strictEqual(e.input,input);const d=Object.getOwnPropertyDescriptor(e,'input');assert.deepStrictEqual([d.writable,d.enumerable,d.configurable],[true,true,true]);out.push([String(e),Reflect.ownKeys(e).filter(k=>k!=='stack')]);return true});
const trace=[],u={};for(const [name,value] of Object.entries({href:'file:///',protocol:'file:',auth:undefined,path:undefined,hostname:'',pathname:'/tmp/a%20b'}))Object.defineProperty(u,name,{get(){trace.push(name);return value}});
const options={get windows(){trace.push('windows');return false}};assert.strictEqual(fileURLToPath(u,options),'/tmp/a b');out.push(['order',trace]);
const marker={};assert.throws(()=>fileURLToPath(null,{get windows(){throw marker}}),e=>e===marker);
for(const name of ['href','protocol','auth','path','hostname','pathname']){const u=new URL('file:///');Object.defineProperty(u,name,{get(){throw marker}});assert.throws(()=>fileURLToPath(u),e=>e===marker);assert.throws(()=>fs.statSync(u),e=>e===marker);}
{const pathname={length:0,toString(){return '/object-path'}},u={href:'file:///',protocol:'file:',hostname:'',pathname};assert.strictEqual(fileURLToPath(u),pathname);}
{const pathname='\ud800',u={href:'file:///',protocol:'file:',hostname:'',pathname};assert.strictEqual(fileURLToPath(u),pathname);}
const originalURL=globalThis.URL,originalIncludes=String.prototype.includes,originalDecode=globalThis.decodeURIComponent;
try{globalThis.URL=function(){throw marker};String.prototype.includes=function(){throw marker};globalThis.decodeURIComponent=function(){throw marker};assert.strictEqual(fileURLToPath('file:///tmp/a%20b'),'/tmp/a b');}finally{globalThis.URL=originalURL;String.prototype.includes=originalIncludes;globalThis.decodeURIComponent=originalDecode;}
console.log(JSON.stringify(out));
