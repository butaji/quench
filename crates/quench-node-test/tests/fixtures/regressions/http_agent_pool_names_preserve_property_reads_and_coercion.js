const agent=new(require('http').Agent)();
for(const options of [undefined,{}, {host:'a',port:80},{host:'a',port:0,localAddress:'b',family:4,socketPath:'/tmp/socket'},{family:'4'},{family:6}]) console.log(agent.getName(options));
const log=[];
const value={ [Symbol.toPrimitive](hint){log.push(hint);return 'custom';} };
const options={get host(){log.push('host');return value},get port(){log.push('port');return value},get localAddress(){log.push('localAddress');return value},get family(){log.push('family');return 6},get socketPath(){log.push('socketPath');return value}};
console.log(agent.getName(options));console.log(JSON.stringify(log));
agent.destroy();
