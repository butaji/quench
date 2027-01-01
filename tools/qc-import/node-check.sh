#!/bin/sh
# Run the same CommonJS programs under Quench and Node.
set -eu
quench=$(realpath "$1")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
echo '{"answer":42}' >answer.json
echo 'module.exports = {answer: require("./answer.json").answer, entry: require.main}' >piece.js
echo 'hi' >input.txt
cat >main.cjs <<'JS'
const path=require("node:path");
console.log(typeof exports, typeof module,this===exports,require.main===module,process.mainModule===module, module.id,module.loaded);
console.log(__filename===module.filename, __dirname===process.cwd(),process.argv[1]===__filename,process.argv.slice(2).join(","), require.cache[__filename]===module);
console.log(path===require('path'),path.resolve('x')===process.cwd()+'/x',path.join('a','..','c'),path.basename('/dir/name.txt','.txt'),path.extname('x.y'));
console.log(require('node:process')===process,require.resolve('node:path'));
const a=require('./piece'); console.log(a.answer,a===require('./piece.js'),require.resolve('./piece')===__dirname+'/piece.js',a.entry===module);
try{require('./missing')}catch(e){console.log(e.code)}
const fs=require('fs'); console.log(fs.existsSync('./piece.js'),fs.readFileSync('input.txt','utf8').trim());
const dynamic = require, alt = dynamic("path"), orig = alt.isAbsolute
console.log(orig("/root"),orig("file"),orig.length)
alt.isAbsolute = () => false
console.log(path.isAbsolute("/root"), orig("/root"))
path.isAbsolute = orig
try { alt.isAbsolute(0) } catch (e) { console.log(e.name) }
let count=0
Object.defineProperty(alt,"isAbsolute",{get(){ count++; return orig }})
console.log(path.isAbsolute("x"),path.isAbsolute("/x"),count)
require.cache[require.resolve("./piece")].exports=12
console.log(dynamic("./piece"))
delete require.cache[require.resolve("./piece")]
console.log(dynamic("./piece").answer)
try { fs.readFileSync("missing","utf8") } catch (e) { console.log(e.code) }
process.env.QX_NODE_FLAG += "!"
console.log(process.env.QX_NODE_FLAG)
JS
export QX_NODE_FLAG=ok
node main.cjs one two >want
"$quench" --node main.cjs one two >got
diff -u want got
status() {
    want=$1
    shift
    got=0
    "$quench" "$@" >out 2>err || got=$?
    test "$got" = "$want"
}
echo 'process.exitCode = 7' >exit.js
status 7 --node exit.js
echo 'process.exit(5)' >exit.js
status 5 --node exit.js
for mode in --js --module; do
    status 96 "$mode" exit.js
    grep -Fq 'process-exit %exit unsupported' err
done
# The native reader must not follow a symlink or leave the working directory.
ln -s input.txt link.txt
echo 'const fs=require("fs"); console.log(fs.existsSync("link.txt"),fs.existsSync("../main.cjs"))' >outside.cjs
status 0 --node outside.cjs
grep -qx 'false false' out
