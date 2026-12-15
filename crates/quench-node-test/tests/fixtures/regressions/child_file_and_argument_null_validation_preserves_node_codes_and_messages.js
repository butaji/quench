// timeout: 5
const cp=require('child_process'),assert=require('assert'),result=[];
for(const spawn of [cp.spawn,cp.spawnSync]){
 for(const file of [undefined,null,1,false,{},[],'','bad\0file'])try{spawn(file,[]);assert.fail('expected file rejection')}catch(error){result.push([error.name,error.code,error.message]);}
 try{spawn(process.execPath,['bad\0argument']);assert.fail('expected argument rejection')}catch(error){result.push([error.name,error.code,error.message]);}
}
console.log(JSON.stringify(result));
