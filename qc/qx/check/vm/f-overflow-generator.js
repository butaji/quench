function deep(){return deep()+1}
let got=[];
function* g(){deep()} try{g().next()}catch(e){got.push(e.name)}
try{[...{*[Symbol.iterator](){deep()}}]}catch(e){got.push(e.name)}
(async()=>{try{await (async()=>{deep()})()}catch(e){got.push(e.name)}
 async function* ag(){deep()} try{await ag().next()}catch(e){got.push(e.name)} print(got.join()==="RangeError,RangeError,RangeError,RangeError"?"ok":got.join())})();
