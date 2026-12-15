const assert=require('assert'),{spawn}=require('child_process');
const source=spawn('cat',{stdio:['pipe','pipe','inherit']});
const head=spawn('head',['-n1'],{stdio:[source.stdout,'pipe','inherit']});
let first='',rest='';head.stdout.setEncoding('utf8');head.stdout.on('data',chunk=>first+=chunk);
head.on('exit',()=>{source.stdout.setEncoding('utf8');source.stdout.on('data',chunk=>rest+=chunk);source.stdin.end('rest\n');source.stdout.resume();});
source.on('close',code=>{assert.strictEqual(code,0);assert.strictEqual(first,'first\n');assert.strictEqual(rest,'rest\n');console.log('complete');});
source.stdin.write('first\n');
