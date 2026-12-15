const state=()=>[RegExp.input,RegExp.lastMatch,RegExp.lastParen,RegExp.leftContext,RegExp.rightContext,RegExp.$1,RegExp.$2,RegExp.$9];
/(before)-(after)/.exec('leftbefore-afterright');RegExp.input='caller input';const before=JSON.stringify(state());
const crypto=require('crypto');const after=JSON.stringify(state());
const stream=require('stream');const promises=require('stream/promises');
console.log(before===after,stream.promises===promises,stream.Stream===stream);
const hash=crypto.createHash('sha256');console.log(hash instanceof stream.Transform);
hash.on('data',chunk=>console.log(chunk.toString('hex')));hash.end('abc');
