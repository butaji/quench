{ class P{ #a=1; static is(o){ return #a in o } }; console.log(P.is(new P()),P.is({})) }
{ class P{ #a=1; get v(){ return this.#a } }; const p=new P(); console.log(p.v); p['#a']=5; console.log(p.v,p['#a']) }
{ class P{ #a=1; }; const p=new P(); p['#a']=5; console.log(Object.keys(p).join()) }
{ class P{ #a=1; #m(){ return 7 } n(){ return this.#m() } }; console.log(new P().n()) }
{ class P{ #a=1;  }; const p=new P(); console.log(JSON.stringify(p)); p.b=2; console.log(JSON.stringify(p)); for(const k in p) console.log(k) }
{ class P{ #a=1;  }; const p=new P(); p.b=2; console.log(Object.entries(p).join(), JSON.stringify({...p}),JSON.stringify(Object.assign({},p)),JSON.stringify(structuredClone(p)),Object.getOwnPropertyNames(p).join(), Reflect.ownKeys(p).length) }
{ class P{ static #n=0; static make(){ P.#n++; P.#n+=2; return P.#n } #q=[1,2]; get(){ return this.#q[1]+this.#q.length } #f=()=>3; call(){ return this.#f() } }; console.log(P.make(),P.make(),new P().get(),new P().call()) }
{ class P{ #a=1; eq(o){ return o.#a===this.#a } set(v){ [this.#a]=[v]; ({x:this.#a}={x:v+1}); return this.#a } del(){ return this.#a?.b } }; console.log(new P().eq(new P()), new P().set(5), new P().del()) }
{ class P{ #q=[1,2]; get(){ return this.#q[1]+this.#q.length } #f=()=>3; call(){ return this.#f() } }; console.log(new P().get(),new P().call()) }
{ class P{ #q=[1,2]; get(){ return this.#q[1] } #f=1; }; console.log(new P().get()) }
{ class P{ #q=[1,2]; get(){ return this.#q[1] } #f=()=>3; }; console.log(new P().get()) }
{ class P{ #q=2; get(){ return this.#q } #f=()=>3; }; console.log(new P().get()) }
{ class P{ static #n=0; static make(){ P.#n++; return P.#n } #q=[1,2]; get(){ return this.#q[1] } }; console.log(P.make(),new P().get()) }
{ class P{ static #n=0; static make(){ return P.#n } #f=()=>3; call(){ return this.#f() } }; console.log(P.make(),P.make(),new P().call()) }
{ class P{ static #n=0; static make(){ P.#n++; return P.#n } #f=()=>3; call(){ return this.#f() } }; console.log(P.make(),new P().call()) }
