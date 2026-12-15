// flags: --no-warnings
// timeout: 5
const {Console}=require('console'),result=[],sink={write(){},on(){},removeListener(){}};
const c=new Console(sink,sink);c.log=(...args)=>result.push(['log',...args]);process.emitWarning=message=>result.push(['warning',message]);
c.count('x');c.count('x');c.countReset('x');c.countReset('x');c.count('x');c.count({toString(){return 'object'}});c.countReset({toString(){return 'object'}});
try{c.count(Symbol('x'))}catch(e){result.push(['error',e.name])}
process.hrtime=previous=>previous===undefined?[1,0]:[0,123000];
c.time('a');c.time('a');c.timeLog('a','extra');c.timeEnd('a');c.timeLog('a');c.timeEnd('a');
const trace=[],label={toString(){trace.push('label');return 'b'}};c.time(label);c.timeEnd(label);result.push(trace);
console.log(JSON.stringify(result));
