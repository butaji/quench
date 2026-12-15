'use strict';
const {Readable}=require('stream');const out=[];let reads=0;
const stream=new Readable({read(){reads++;this.push('x');this.push(null);}});
stream.readableFlowing=false;stream.on('data',data=>out.push(['data',data.toString()]));
out.push(['initial',stream.isPaused(),stream.readableFlowing,reads]);
process.nextTick(()=>{out.push(['tick',stream.isPaused(),stream.readableFlowing,reads]);stream.resume();});
stream.on('end',()=>{out.push(['end',reads]);console.log(JSON.stringify(out));});
