(async()=>{
const out=[];
for(const file of ['esm.js','meta.js','lexical.js','destructure.js','script.js','string.js','await-name.js','hashbang.js','bom.js','common/value.js','common/explicit.mjs','common/no-extension','module/value.js','module/explicit.cjs','module/no-extension','module/unregistered.txt','unknown/value.js','node_modules/pkg/index.js']){
 const value=require('./'+file);out.push([file,typeof value,typeof value==='object'?Object.keys(value):value,typeof value==='object'?value.n:null]);
}
out.push(['effects',detectedMeta.endsWith('/meta.js'),detectedLexical,detectedDestructure]);
out.push(['dynamic',(await require('./dynamic.js')()).n]);
try{require('./async.js');throw Error('unexpected success')}catch(e){out.push(['async',e.name,e.code,globalThis.detectedStarted===undefined]);}
await import('./async.js');out.push(['later',detectedStarted,detectedFinished]);
console.log(JSON.stringify({complete:true,out}));
})().catch(e=>{console.error(e.stack);process.exitCode=1});
