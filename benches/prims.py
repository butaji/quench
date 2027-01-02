# prims.py QUENCH FOLDER OUT.json [modes] [names..]
# One primitive per file: NAME.wasm exports run(n), or NAME.js defines function run(n); n = how often the primitive happens. Each answers with a number that all engines must agree on.
# Of each: ns for one when warm (least of 5 rounds of about 30 ms), and ms lost before that (time of the rounds while it warmed up, less what they would have taken warm).
# Modes: def and aot against node and bun, noj against bun without JIT.
import base64,json,os,subprocess,sys,tempfile
quench,folder,out=sys.argv[1:4]; rest=sys.argv[4:]
MODES={'noj','def','aot','node','bun','bunoff'}
modes=rest[0].split(',') if rest and set(rest[0].split(','))<=MODES else ['def','aot','node','bun']
if rest and set(rest[0].split(','))<=MODES: rest=rest[1:]
WASM='''var bytes=new Uint8Array(%d),text="%s";
for(var i=0,c="0123456789abcdef";i<bytes.length;i++)bytes[i]=c.indexOf(text[2*i])*16+c.indexOf(text[2*i+1]);
var made=new WebAssembly.Instance(new WebAssembly.Module(bytes),{env:{f:function(x){return x+3|0}}}).exports;
var run=made.run||function(n){var s=0,one=made.one;for(var i=0;i<n;i++)s=one(s);return s};
'''
TAIL='''
;(function(){var n=1,all=0,done=0,t,d;
for(;;){t=performance.now();run(n);d=performance.now()-t;all+=d;done+=n;if(d>=30||n>1e9)break;n=d>1?Math.ceil(n*Math.min(4,36/d)):n*4}
var best=1e99;for(var k=0;k<5;k++){t=performance.now();run(n);d=performance.now()-t;if(d<best)best=d}
console.log("prim "+best/n*1e6+" "+Math.max(0,all-done*best/n)+" "+run(1000))})();
'''
tmp=tempfile.mkdtemp(); res={}
for f in sorted(os.listdir(folder)):
    name,ext=os.path.splitext(f)
    if ext not in('.wasm','.js') or rest and name not in rest: continue
    b=open(os.path.join(folder,f),'rb').read()
    js=(WASM%(len(b),b.hex()) if ext=='.wasm' else b.decode())+TAIL
    p=os.path.join(tmp,name+'.js'); open(p,'w').write(js); res[name]={}
    for m in modes:
        env=dict(os.environ)
        cmd={'noj':[quench,'--no-jit',p],'def':[quench,p],'aot':[p+'.x'],'node':['node',p],'bun':['bun',p],'bunoff':['bun',p]}[m]
        if m=='bunoff': env['BUN_JSC_useJIT']='0'
        try:
            if m=='aot': subprocess.run([quench,'aot',p,p+'.x'],capture_output=True,timeout=60)
            t=subprocess.run(cmd,capture_output=True,text=True,timeout=60,env=env,cwd=tmp).stdout
            l=[x for x in t.split('\n') if x.startswith('prim ')]
            if l: a=l[0].split(); res[name][m]=[float(a[1]),float(a[2]),a[3]]
        except (subprocess.TimeoutExpired,OSError): pass
    r=res[name]; peers=[r[x] for x in('node','bun') if x in r]
    line=f'{name:22}'+''.join(f'{m} {r[m][0]:9.2f} ns {r[m][1]:6.1f} ms | ' if m in r else f'{m} failed | ' for m in modes)
    for m in('def','aot'):
        if m in r and peers: line+=f' {m} x{r[m][0]/min(p[0] for p in peers):.2f}'
    if 'noj' in r and 'bunoff' in r: line+=f" noj x{r['noj'][0]/r['bunoff'][0]:.2f}"
    if len({v[2] for v in r.values()})>1: line+='  ANSWERS DIFFER '+str({m:v[2] for m,v in r.items()})
    print(line,flush=True)
json.dump(res,open(out,'w'))
