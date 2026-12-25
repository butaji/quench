// The bindings that need no system: constants, engine questions and hooks into the loop of main.mjs.
const nop = () => {}, PLAIN = /^file:\/\/\/[\w@+~./-]*$/, MODULE = /(?:^|[;}])\s*(import(\s+[\w$]|\s*[{*'"])|export(\s+\w|\s*[{*]))|\bimport\.meta\b/m;
/** A CommonJS body as a function; and the test for an unmarked file: it has module syntax and is no CommonJS body. */
// A path of plain names is its own URL; only another one needs the parser.
const NAMES = /^(?:\/(?!\.{1,2}(?:\/|$))[\w@+.-]+)+$/, href = (e, f) => NAMES.test(f) ? 'file://' + f : e.require('internal/url').pathToFileURL(f).href;
// Text that starts with an import declaration is a module and nothing else: no CommonJS body has to be tried first. (`import x = require()` is TypeScript's own.)
const LEADS = /^(?:#!.*)?(?:\s|\/\/.*|\/\*[^]*?\*\/)*import(?:\s*[{*'"]|\s+(?![\w$]+\s*=)[\w$])/;
/** Built-in modules whose exports are the same in every run: they are linked in the image. */
export const FIXED = ['buffer', 'child_process', 'events', 'fs', 'os', 'path', 'stream', 'url', 'util'];
const fixed = new Map(FIXED.flatMap((m) => [[m, m], ['node:' + m, m]]));
// What told that a file is no module is its compiled function, so the loader that asks for it next gets that one.
let made;
// A relative request is asked of the system directly: the real path of that file, or with one of EXTS after its name. A TypeScript file's request is then found by the rule the type checker uses (no ending, tsconfig's paths); anything else goes to Node's resolver.
const TYPED = /\.(?:[cm]?ts|tsx)$/;
const found = (e, from, spec, exts) => (spec[0] === '.' && (spec[1] === '/' || spec[1] === '.' && spec[2] === '/') && !/\/\.{0,2}$/.test(spec) && !e.options['--preserve-symlinks'] ? e.H.find(from, spec, exts) : undefined) ?? (TYPED.test(from) ? e.H.find(from, spec) ?? undefined : undefined);
// A TypeScript file that starts with "use sound" is a module: its casts are tested, and a wrapped body would hide the word that says so.
const sound = (f, src) => TYPED.test(f) && /^(['"])use sound\1/.test(src);
const cjs = (e, src, url) => { const m = made; made = undefined; return m?.url === url && m.src === src ? m.fn : e.H.compile(url, `function (exports, require, module, __filename, __dirname) {${src.replace(/^#!.*/, '')}\n}`); };
// A text that CommonJS refuses is a module when it has module syntax, or when only the wrapper is in its way: it declares one of the wrapper's names, or awaits at its top.
const ONLY_COMMON = /\bawait\b|\b(?:let|const|class)\b[^;]*?\b(?:exports|require|module|__(?:file|dir)name)\b/;
const refusedModule = (e, src, url) => { if (MODULE.test(src)) return true; try { e.H.compile(url, `async function () {${src.replace(/^#!.*/, '')}\n}`); return true; } catch { return false; } };
const isModule = (e, src, f) => { if (f && sound(f, src)) return true; if (!MODULE.test(src) && !ONLY_COMMON.test(src)) return false; const url = f ? href(e, f) : 'file:///'; try { const fn = cjs(e, src, url); made = { url, src, fn }; return false; } catch { return refusedModule(e, src, url); } };
export default {
 builtins:e=>({builtinIds:e.ids,natives:Object.fromEntries(e.ids.map(i=>[i,''])),config:JSON.stringify({target_defaults:{cflags:[],default_configuration:'Release',defines:[],include_dirs:[],libraries:[]},variables:{napi_build_version:'10',node_use_amaro:true,host_arch:'x64',target_arch:'x64',node_byteorder:'little',node_module_version:+e.K.versions.modules,node_prefix:'/usr/local',node_use_openssl:true,shlib_suffix:'so.'+e.K.versions.modules,...Object.fromEntries('asan clang coverage tsan ubsan v8_enable_31bit_smis_on_64bit_arch v8_enable_pointer_compression v8_enable_pointer_compression_shared_cage v8_enable_sandbox v8_enable_webassembly'.split(' ').map(k=>[k,0])),...Object.fromEntries('control_flow_guard debug_node enable_lto enable_pgo_generate enable_pgo_use error_on_warn node_shared node_with_ltcg openssl_is_fips v8_enable_inspector'.split(' ').map(k=>[k,false]))}}),compileFunction:e.compile,setInternalLoaders(ib,rq){e.internalBinding=ib;e.require=rq},builtinCategories:{cannotBeRequired:[],canBeRequired:e.ids},hasCachedBuiltins:()=>true}),
 // ES modules: Quench links and runs the graph itself and asks only these three questions; Node's resolver and CommonJS loader answer.
 module_wrap(e) {
  const R = (m) => e.require(m), named = (x) => { const o = { __proto__: null }; if (x !== null && (typeof x === 'object' || typeof x === 'function')) for (const k of Object.keys(x)) try { o[k] = x[k]; } catch {} o.default = x; return o; };
  const src = (f) => { const b = e.slurp(f, e.page()); if (typeof b === 'number') throw e.err(b, 'open', f); return e.dec(b).replace(/^#!.*/, ''); }, file = (u) => PLAIN.test(u) ? u.slice(7) : R('internal/url').fileURLToPath(u);
  const dirs = new Map(), near = (base, spec) => { const f = PLAIN.test(base) && /^[\w@+~./-]+$/.test(spec) && found(e, base.slice(7), spec, []), u = `file://${f}`; if (f && PLAIN.test(u)) return u; };
  // With hooks (module.register starts a thread for them, module.registerHooks fills a list), Node's own loader answers.
  const hooked = () => (e.hooks || R('internal/modules/customization_hooks').loadHooks.length || R('internal/modules/customization_hooks').resolveHooks.length) && R('internal/modules/esm/loader').getOrInitializeCascadedLoader(), said = new Map();
  let ready, synced = false; // the text of the main module, which is read before it is asked for; whether a program changed what built-in modules export
  e.H.host(e.boot = {
   // import() in a text of node:vm is answered by the callback given with that text.
   imports(base, spec, o) { const at = /^vm:(\d+)\n/.exec(base); if (at) return e.importing(e.origins[at[1]], `${spec}`, { __proto__: null, ...o?.with }, base.slice(at[0].length)); },
   resolve(base, spec) {
    if (base === 'node' && process.argv[1]) base = e.where(); // a text given to Function stands in the module that runs it
    if (!/^[a-z]+:/i.test(base)) base = R('internal/url').pathToFileURL(R('path').resolve(base)).href; // [eval] and the like stand in the working directory
    const by = hooked(); if (by && spec !== base) { const { url, format } = by.resolveSync(spec, base); said.set(url, format); return url; }
    if (fixed.has(spec)) return (synced ? 'builtin:' : 'node:') + fixed.get(spec);
    let dir = dirs.get(base); if (dir === undefined) dirs.set(base, dir = PLAIN.test(base) ? base.slice(0, base.lastIndexOf('/') + 1) : base);
    const key = `${dir}\n${spec}${TYPED.test(base) ? '\n' : ''}`; let u = spec === base ? spec : urls.get(key);
    if (u === undefined) urls.set(key, u = near(base, spec) ?? R('internal/modules/esm/resolve').defaultResolve(spec, { __proto__: null, parentURL: base, conditions: undefined, importAttributes: {} }).url);
    return u;
   },
   load(key) {
    const [url, type] = key.split('\n'); if (ready?.url === url) { const s = ready.src; ready = undefined; return s; } if (url.startsWith('node:')) return named(R(url.slice(5))); if (url.startsWith('builtin:')) return named(R(url.slice(8))); if (texts.has(url)) return texts.get(url);
    const by = hooked(); if (by) { const w = by.loadAndTranslateForRequireInImportedCJS(url, { format: said.get(url), importAttributes: type ? { type } : {} }); if (texts.has(url)) return texts.get(url); w.start(); return w.names; }
    if (url.startsWith('data:')) { const m = /^data:([^,]*?)(;base64)?,(.*)$/s.exec(url), t = m[2] ? atob(m[3]) : decodeURIComponent(m[3]); return m[1] === 'application/json' ? { default: JSON.parse(t) } : t; }
    const f = file(url); if (type === 'json') return { default: JSON.parse(src(f)) };
    const type0 = f.endsWith('.mjs') ? 'module' : f.endsWith('.js') ? e.binding('modules').getNearestParentPackageJSONType(f) : 'none';
    const fmt = type0 !== 'none' ? type0 : R('internal/modules/esm/get_format').defaultGetFormat(new (R('internal/url').URL)(url), { __proto__: null });
    if (fmt !== 'commonjs' && fmt !== 'json') { const s = src(f); if (fmt?.startsWith('module') || fmt !== 'commonjs-typescript' && isModule(e, s, f)) return s; }
    const x = R('internal/modules/cjs/loader').Module._load(f); const m = named(x); if (x != null && Object.hasOwn(Object(x), '__esModule')) m.__esModule = x.__esModule; return m;
   },
   meta(m, key) { m.url = key.split('\n')[0]; if (m.url.startsWith('file:')) { m.filename = file(m.url); m.dirname = R('path').dirname(m.filename); } m.resolve = (s) => { try { return this.resolve(m.url, `${s}`); } catch (x) { if (x.code === 'ERR_MODULE_NOT_FOUND' && x.url) return x.url; throw x; } }; },
  });
  const texts = new Map(), urls = new Map(), kLinked = 2, kEvaluated = 4, kErrored = 5;
  class ModuleWrap {
   constructor(url, context, a, b) { this.url = url; this.status = 0; if (typeof a === 'string') texts.set(url, a.replace(/^#!.*/, '')); else { this.run = b; this.names = { __proto__: null }; for (const k of a) this.names[k] = undefined; } }
   getModuleRequests() { return []; } link() {} instantiate() { this.status = kLinked; } instantiateSync() { this.status = kLinked; return false; } isGraphAsync() { return !!this.wait; } hasTopLevelAwait() { return !!this.wait; }
   setExport(k, v) { this.names[k] = v; } getStatus() { return this.status; } getError() { return this.error; } getNamespace() { return this.space ?? this.names; } getNamespaceSync() { return this.getNamespace(); }
   start() { if (this.status < kEvaluated) try { if (this.run) { this.run(); if (/^(node|file):/.test(this.url)) { texts.set(this.url, this.names); [this.space] = e.H.module(this.url); } } else [this.names, this.wait] = e.H.module(this.url); this.status = kEvaluated; } catch (x) { this.status = kErrored; this.error = x; } if (this.status === kErrored) throw this.error; return this.wait; }
   async evaluate() { await this.start(); } evaluateSync(f, parent) { const p = this.start(); if (p && (e.H.jobs(), e.H.promise(p)[0]) === 'rejected') throw e.H.promise(p)[1]; if (p && e.H.promise(p)[0] === 'pending') { const { ERR_REQUIRE_ASYNC_MODULE: E } = R('internal/errors').codes; throw new E(f, parent); } return this.names; }
  }
  // The options that have a say in how the main file is found and loaded, and what each is by itself.
  const asked = ['--import', '--require', '--experimental-loader', '--entry-url', '--experimental-default-type', '--preserve-symlinks', '--preserve-symlinks-main', '--inspect-brk', '--enable-source-maps', '--experimental-strip-types', '--experimental-transform-types', '--experimental-detect-module'];
  /** The URL of the file MAIN when it is a module for sure and none of those options was given. Any other main file goes through Node's loaders. */
  const mainModule = (main) => {
   if (typeof main !== 'string' || asked.some((k) => { const v = e.options[k]; return Array.isArray(v) ? v.length : v !== e.K.options[k].value; })) return;
   const f = e.H.find(main, './' + main.slice(main.lastIndexOf('/') + 1), []), end = f && /\.(m?)[jt]s$/.exec(f); if (!end || f.includes('/node_modules/')) return;
   const type = end[1] ? 'module' : e.binding('modules').getNearestParentPackageJSONType(f); if (type === 'commonjs') return;
   const b = e.slurp(f, e.page()); if (typeof b === 'number') return;
   const s = e.dec(b); if (type !== 'module' && !LEADS.test(s)) return;
   ready = { url: href(e, f), src: s.replace(/^#!.*/, '') }; return ready.url;
  };
  return { mainModule, runModule: (url) => e.H.module(url)[1], syncBuiltins() { synced = true; }, kUninstantiated: 0, kInstantiating: 1, kInstantiated: kLinked, kEvaluating: 3, kEvaluated, kErrored, ModuleWrap, setImportModuleDynamicallyCallback(f) { e.importing = f; }, setInitializeImportMetaObjectCallback: nop, createRequiredModuleFacade: (w) => Object.freeze(Object.assign(Object.create(null), w.names, { __esModule: true })) };
 },
 errors:e=>({getErrorSourcePositions:()=>({sourceLine:'',startColumn:0}),noSideEffectsToString:String,triggerUncaughtException(x,p){e.fatal(x,p)},exitCodes:{kNoFailure:0,kGenericUserError:1},setPrepareStackTraceCallback:nop,setGetSourceMapErrorSource:nop,setSourceMapsEnabled:nop,setMaybeCacheGeneratedSourceMap:nop,setEnhanceStackForFatalException:nop}),
 constants:e=>{const fix=o=>{for(const[k,v]of Object.entries(o))typeof v=='object'?fix(v):Object.defineProperty(o,k,{writable:false,configurable:false})},c=e.K.constants;fix(c);return c}, // each constant is fixed; Node's lib adds its own beside them
 uv:e=>{const o={};const m=new Map();for(const n in e.K.uv){const [name,msg]=e.K.uv[n];o['UV_'+name]=+n;m.set(+n,[name,msg])}return {...o,errname:n=>m.get(n)?.[0]??'Unknown system error '+n,getErrorMap:()=>m,getErrorMessage:n=>m.get(n)?.[1]}},
 util:e=>({constants:e.K.pick(['kPending','kFulfilled','kRejected','kExiting','kExitCode','kHasExitCode','ALL_PROPERTIES','ONLY_WRITABLE','ONLY_ENUMERABLE','ONLY_CONFIGURABLE','SKIP_STRINGS','SKIP_SYMBOLS','kDisallowCloneAndTransfer','kTransferable','kCloneable']),privateSymbols:e.privateSymbols,shouldAbortOnUncaughtToggle:[0],
   defineLazyProperties(t,id,ks,en=true){for(const k of ks){let v,s;Object.defineProperty(t,k,{__proto__:null,enumerable:en,configurable:true,get(){return s?v:(s=1,v=e.require(id)[k])},set(x){s=1;v=x}})}},
   getOwnNonIndexProperties:(o,f)=>{return e.H.names(o).filter(k=>!(f&2&&!Object.prototype.propertyIsEnumerable.call(o,k)||f&16&&typeof k==='symbol'));},
   getConstructorName(o){for(;o;o=Object.getPrototypeOf(o)){const d=Object.getOwnPropertyDescriptor(o,'constructor');if(d&&typeof d.value=='function'&&d.value.name)return d.value.name}return ''},
   getProxyDetails(p,both=true){const d=e.H.proxy(p);return d&&(both?d:d[0])},getCallerLocation:nop,framed:e.framed,usual:e.usual,isInsideNodeModules:()=>/[\\/]node_modules[\\/]/.test(e.where()),getCallSites:n=>Array.from({length:Math.min(n,10)},()=>({functionName:'',scriptId:'0',scriptName:e.where(),lineNumber:1,columnNumber:1,column:1})),isConstructor(f){try{Reflect.construct(Object,[],f);return true}catch{return false}},getPromiseDetails(p){const [s,v]=e.H.promise(p);return s=='pending'?[0]:[s=='fulfilled'?1:2,v]},previewEntries:(o,it)=>{const a=[...o];return it?[a.flat(),a.length&&Array.isArray(a[0])]:a.flat()},
   guessHandleType:fd=>{const b=new Uint32Array(36);if(e.sys('fstat',fd,b)<0)return 6;const m=b[6]&e.C.S_IFMT;if(m===e.C.S_IFSOCK){const o=n=>{const v=new Int32Array(1);e.sys('getsockopt',fd,e.C.SOL_SOCKET,n,v,Int32Array.of(4));return v[0]};return o(e.C.SO_DOMAIN)===1?4:o(e.C.SO_TYPE)===1?0:2}return m===e.C.S_IFIFO?4:m===e.C.S_IFCHR&&e.sys('ioctl',fd,e.C.TCGETS,new Uint8Array(64))>=0?1:3},toUSVString:s=>String(s).toWellFormed(),sleep:nop,isArrayBufferDetached:b=>b.detached,WeakReference:class{constructor(o){this.o=o}get(){return this.o}incRef(){}decRef(){}}}),
 // What a value is, by the class the engine gave it.
 types:e=>{const kind={AnyArrayBuffer:'arraybuffer sharedarraybuffer',ArgumentsObject:'arguments margs',ArrayBuffer:'arraybuffer',BigIntObject:'bigint',BooleanObject:'boolean',BoxedPrimitive:'number string boolean bigint symbol',DataView:'dataview',Date:'date',GeneratorObject:'generator',Map:'map',MapIterator:'mapiter',ModuleNamespaceObject:'module',NativeError:'error',NumberObject:'number',Promise:'promise',Proxy:'proxy',RegExp:'regexp',Set:'set',SetIterator:'setiter',SharedArrayBuffer:'sharedarraybuffer',StringObject:'string',SymbolObject:'symbol',WeakMap:'weakmap',WeakSet:'weakset'};
   const AG=(async function*(){}).constructor,fn=(...cs)=>v=>typeof v=='function'&&cs.some(c=>v instanceof c),no=()=>false;
   return{...Object.fromEntries(Object.entries(kind).map(([n,ks])=>{ks=ks.split(' ');return['is'+n,v=>ks.includes(e.H.kind(v))]})),isAsyncFunction:fn((async()=>{}).constructor,AG),isGeneratorFunction:fn((function*(){}).constructor,AG),isExternal:v=>!!e.externals?.has(v),isCryptoKey:no,isKeyObject:no}},
 symbols:e=>e.isolateSymbols,
 config:e=>({hasIntl:true,hasSmallICU:false,hasInspector:true,noBrowserGlobals:false,hasOpenSSL:true,openSSLIsBoringSSL:false,fipsMode:false,hasTracing:false,hasNodeOptions:true,isDebugBuild:false,bits:64,hasDtrace:false,getDefaultLocale:()=>'en-US'}),
 options:e=>({getCLIOptionsValues:()=>new Proxy(e.options,{get:(t,k)=>k in t||typeof k!='string'||!k.startsWith('--no-')?t[k]:!t['--'+k.slice(5)]}),getEnvOptionsInputType:()=>new Map,getEmbedderOptions:()=>({shouldNotRegisterESMLoader:true,noGlobalSearchPaths:false,noBrowserGlobals:false,hasEmbedderPreload:false}),getCLIOptionsInfo:()=>({options:new Map(Object.entries(e.K.options)),aliases:new Map(Object.entries(e.K.aliases))}),envSettings:e.K.pick(['kAllowedInEnvvar','kDisallowedInEnvvar']),types:e.K.pick(['kNoOp','kV8Option','kBoolean','kInteger','kUInteger','kString','kHostPort','kStringList']),noGlobalSearchPaths:false}),
 trace_events:e=>({isTraceCategoryEnabled:()=>false,trace:nop,setTraceCategoryStateUpdateHandler:nop,available:false,getCategoryEnabledBuffer:()=>new Uint8Array(1)}),
 task_queue:e=>({tickInfo:e.tickInfo=new Int32Array(2),runMicrotasks:()=>{e.micro()},setTickCallback(f){e.onTick=()=>f.call(e.process)},enqueueMicrotask(f){Promise.resolve().then(()=>{try{f()}catch(x){e.fatal(x,false)}})},setPromiseRejectCallback(f){e.onReject=f},promiseRejectEvents:e.K.pick(['kPromiseRejectWithNoHandler','kPromiseHandlerAddedAfterReject','kPromiseResolveAfterResolved','kPromiseRejectAfterResolved'])}),
 timers:e=>({setupTimers(a,b){e.onImmediate=a;e.onTimers=b},scheduleTimer(ms){e.loop.due=e.tick()+Math.max(1,ms)},toggleTimerRef(r){e.loop.timerRef=r},toggleImmediateRef:nop,getLibuvNow:()=>e.tick(),immediateInfo:e.immediateInfo=new Uint32Array(3),timeoutInfo:new Int32Array(1)}),
 performance:e=>({markBootstrapComplete:nop,setupObservers:nop,installGarbageCollectionTracking:nop,removeGarbageCollectionTracking:nop,notify:nop,loopIdleTime:()=>0,constants:{NODE_PERFORMANCE_ENTRY_TYPE_GC:0,NODE_PERFORMANCE_ENTRY_TYPE_HTTP:1,NODE_PERFORMANCE_ENTRY_TYPE_HTTP2:2,NODE_PERFORMANCE_ENTRY_TYPE_NET:3,NODE_PERFORMANCE_ENTRY_TYPE_DNS:4,NODE_PERFORMANCE_MILESTONE_TIME_ORIGIN_TIMESTAMP:0,NODE_PERFORMANCE_MILESTONE_TIME_ORIGIN:1,NODE_PERFORMANCE_MILESTONE_ENVIRONMENT:2,NODE_PERFORMANCE_MILESTONE_NODE_START:3,NODE_PERFORMANCE_MILESTONE_V8_START:4,NODE_PERFORMANCE_MILESTONE_LOOP_START:5,NODE_PERFORMANCE_MILESTONE_LOOP_EXIT:6,NODE_PERFORMANCE_MILESTONE_BOOTSTRAP_COMPLETE:7},observerCounts:new Uint32Array(5),milestones:e.milestones=new Float64Array(8),now:()=>e.now()-e.t0}),
 mksnapshot:e=>({setSerializeCallback:nop,setDeserializeCallback:nop,setDeserializeMainFunction:nop,isBuildingSnapshotBuffer:new Uint8Array(1),runEmbedderPreload:nop,compileSerializeMain:nop,anonymousMainPath:'__node_anonymous_main'}),
 async_context_frame:e=>({getContinuationPreservedEmbedderData:()=>e.boot.frame,setContinuationPreservedEmbedderData(v){e.boot.frame=v}}),
 // A vm context is a realm; the sandbox's properties are copied in before a script and back after it.
 sea:e=>({isSea:()=>!!e.app,isExperimentalSeaWarningNeeded:()=>false}),
  contextify:e=>{return({compileFunctionForCJSLoader(src,file,sea,detect){if(sound(file,src)){if(detect)return{canParseAsESM:true,sourceMapURL:undefined,cachedDataRejected:false,function:undefined};throw new SyntaxError(`"use sound" needs a module: ${file}`)}if(sea)return{canParseAsESM:false,sourceMapURL:undefined,cachedDataRejected:false,function:e.app};let f;try{f=cjs(e,src,href(e,file))}catch(x){if(refusedModule(e,src,href(e,file)))return{canParseAsESM:true,sourceMapURL:undefined,function:undefined};throw x}return{canParseAsESM:false,sourceMapURL:undefined,function(...a){e.loading.push(file);try{return Reflect.apply(f,this,a)}finally{e.loading.pop()}}}},
   containsModuleSyntax:(s,f)=>isModule(e,s,f),shouldRetryAsESM:()=>false,startSigintWatchdog:()=>true,stopSigintWatchdog:()=>false,watchdogHasPendingSigint:()=>false,constants:{measureMemory:{mode:{SUMMARY:0,DETAILED:1},execution:{DEFAULT:0,EAGER:1}}},measureMemory:nop})},
 modules:e=>{const path=()=>e.require('path'),cache=new Map,read=f=>{if(cache.has(f))return cache.get(f);let r;const b=e.slurp(f,e.page());if(typeof b!='number'){let j;try{j=JSON.parse(e.dec(b))}catch(x){const{ERR_INVALID_PACKAGE_CONFIG:E}=e.require('internal/errors').codes;throw new E(f,undefined,x.message)}const s=k=>typeof j[k]=='string'?j[k]:undefined,o=k=>j[k]===undefined?undefined:typeof j[k]=='string'?j[k]:JSON.stringify(j[k]);r=[s('name'),s('main'),s('type')=='module'||s('type')=='commonjs'?j.type:'none',o('imports'),o('exports'),f];cache.set(f,r)}return r};
   const above=f=>f[0]!='/'||f.endsWith('/')?path().dirname(f):f.slice(0,f.lastIndexOf('/'))||'/',held=(at,find,a)=>{let r=e.scopes.get(at);if(r===undefined)e.scopes.set(at,r=find(a)??null);return r??undefined},up=f=>{const d=above(f);return held(d,over,d)},over=d=>{for(;;d=above(d)){if(d=='/')return read('/package.json');if(!d.endsWith('/node_modules')){const r=read(d+'/package.json');if(r)return r}}},file=u=>u.startsWith('file:')?e.require('internal/url').fileURLToPath(u):u;
   return{found:(from,spec,exts)=>found(e,from,spec,exts),typed:f=>TYPED.test(f),parent:(f,find)=>held(f.slice(0,f.lastIndexOf('/')+1),find,f),readPackageJSON:f=>read(f),getNearestParentPackageJSON:up,getNearestParentPackageJSONType:f=>up(f)?.[2]??'none',getPackageScopeConfig:u=>up(file(u))??'/package.json',getPackageType:u=>up(file(u))?.[2],enableCompileCache:()=>[0],getCompileCacheDir:nop,flushCompileCache:nop,getCompileCacheEntry:nop,saveCompileCacheEntry:nop,cachedCodeTypes:{kStrippedTypeScript:0,kTransformedTypeScript:1,kTransformedTypeScriptWithSourceMaps:2},compileCacheStatus:['FAILED','ENABLED','ALREADY_ENABLED','DISABLED']}},
 permission:e=>({has:()=>true}),
 report:e=>{const s={getDirectory:'',getFilename:'',getCompact:false,getExcludeNetwork:false,getExcludeEnv:false,getSignal:'SIGUSR2',shouldReportOnFatalError:false,shouldReportOnSignal:false,shouldReportOnUncaughtException:false};
   return{...Object.fromEntries(Object.keys(s).flatMap(k=>[[k,()=>s[k]],[k.replace(/^get|^should/,'set'),v=>{s[k]=v}]])),getReport:()=>JSON.stringify({header:{reportVersion:3,nodejsVersion:e.process.version,arch:e.process.arch,platform:e.process.platform,cwd:e.process.cwd(),commandLine:e.argv,glibcVersionRuntime:(b=>(e.H.call(e.H.call(-1,'strcpy'),b,e.H.call(e.H.call(-1,'gnu_get_libc_version'))),e.dec(b,0,b.indexOf(0))))(new Uint8Array(32))},sharedObjects:[],environmentVariables:s.getExcludeEnv?undefined:e.env})}},
 wasm_web_api:e=>({setImplementation:nop}),
 v8:e=>v8(e),inspector:e=>{class Connection{constructor(f){this.f=f}dispatch(m){const{id,method}=JSON.parse(m);this.f(JSON.stringify({id,error:{code:-32601,message:`'${method}' wasn't found`}}))}disconnect(){}}
   const no=()=>{throw new (e.require('internal/errors').codes.ERR_INSPECTOR_NOT_AVAILABLE)()};return{setConsoleExtensionInstaller:nop,registerAsyncHook:nop,setupNetworkTracking:nop,emitProtocolEvent:nop,isEnabled:()=>false,url:nop,console:{},consoleCall:(a,b,...r)=>b(...r),open:no,waitForDebugger:no,Connection,MainThreadConnection:Connection}},profiler:e=>({setCoverageDirectory:nop,setSourceMapCacheGetter:nop,takeCoverage:nop,stopCoverage:nop}),
};
// V8 heap figures: the names and order Node reads; only the resident size is real.
const v8 = (N) => {
  const heap = ['kTotalHeapSizeIndex', 'kTotalHeapSizeExecutableIndex', 'kTotalPhysicalSizeIndex', 'kTotalAvailableSize', 'kUsedHeapSizeIndex', 'kHeapSizeLimitIndex', 'kMallocedMemoryIndex', 'kPeakMallocedMemoryIndex', 'kDoesZapGarbageIndex', 'kNumberOfNativeContextsIndex', 'kNumberOfDetachedContextsIndex', 'kTotalGlobalHandlesSizeIndex', 'kUsedGlobalHandlesSizeIndex', 'kExternalMemoryIndex'];
  const code = ['kCodeAndMetadataSizeIndex', 'kBytecodeAndMetadataSizeIndex', 'kExternalScriptSourceSizeIndex', 'kCPUProfilerMetaDataSizeIndex'], space = ['kSpaceSizeIndex', 'kSpaceUsedSizeIndex', 'kSpaceAvailableSizeIndex', 'kPhysicalSpaceSizeIndex'];
  const stats = new Float64Array(14);
  return { ...Object.fromEntries([heap, code, space].flatMap((l) => l.map((k, i) => [k, i]))), kHeapSpaces: ['old_space'], heapStatisticsBuffer: stats, heapCodeStatisticsBuffer: new Float64Array(4), heapSpaceStatisticsBuffer: new Float64Array(4),
    updateHeapStatisticsBuffer() { const r = +N.dec(N.slurp('/proc/self/statm')).split(' ')[1] * 4096; stats[0] = stats[2] = stats[4] = r; stats[5] = 2 ** 32; stats[3] = 2 ** 32 - r; stats[9] = 1; },
    updateHeapCodeStatisticsBuffer: nop, updateHeapSpaceStatisticsBuffer: nop, setHeapSnapshotNearHeapLimit: nop, setFlagsFromString: nop, cachedDataVersionTag: () => 0, isStringOneByteRepresentation: (s) => !/[^\0-\xff]/.test(s), detailLevel: { DETAILED: 1, BRIEF: 0 } };
};
