const tls=require('tls');const first=tls.getCiphers();console.log(JSON.stringify(first));
console.log(JSON.stringify([tls.getCiphers.name,tls.getCiphers.length,Object.hasOwn(tls.getCiphers,'prototype'),Object.getOwnPropertyDescriptor(tls,'getCiphers')]));
first.length=0;first.push('guest mutation');const next=tls.getCiphers();console.log(JSON.stringify([first===next,next.length,next.includes('guest mutation'),next.every(x=>x===x.toLowerCase())]));
try{Reflect.construct(tls.getCiphers,[]);}catch(e){console.log(e.name);}
globalThis.Array=function(){throw new Error('public Array used')};console.log(tls.getCiphers().length);
