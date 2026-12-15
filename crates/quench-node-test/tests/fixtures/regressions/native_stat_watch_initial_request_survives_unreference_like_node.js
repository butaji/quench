const fs=require('fs');
fs.watchFile('quench-statwatch-initial-missing',{interval:1,persistent:false},()=>console.log('initial'));
console.log('ready');
