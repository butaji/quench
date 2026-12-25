// Node's own modules, each usual function once. What calls a C library (node:crypto, node:zlib) is not here: the build has none.
import fs, { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { appendFile, readFile, writeFile } from 'node:fs/promises';
import { basename, dirname, extname, isAbsolute, join, normalize, parse, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { EventEmitter, once } from 'node:events';
import { format, inspect, parseArgs, promisify, styleText } from 'node:util';
import { PassThrough, Readable, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';
import { performance } from 'node:perf_hooks';
import { StringDecoder } from 'node:string_decoder';
import assert from 'node:assert/strict';
import os from 'node:os';

const out: unknown[] = [], say = (...xs: unknown[]) => { out.push(...xs); }, here = fileURLToPath(import.meta.url), began = performance.now();
say(basename(here, '.ts'), dirname(here), extname(here), isAbsolute(here), normalize('a/../b'), parse(here).name, relative('/a/b', '/a/c'), resolve('x'), sep, pathToFileURL(here).href, os.EOL, os.tmpdir(), os.cpus().length, os.platform());

const dir = mkdtempSync(join(os.tmpdir(), 'first-')), file = join(dir, 'a.txt');
try {
  writeFileSync(file, 'one\ntwo,2\nthree\n'); fs.appendFileSync(file, 'four\n'); mkdirSync(join(dir, 'in/side'), { recursive: true }); fs.copyFileSync(file, join(dir, 'in/b.json')); fs.renameSync(join(dir, 'in/b.json'), join(dir, 'in/c.json'));
  say(existsSync(file), statSync(file).size, statSync(dir).isDirectory(), readFileSync(file, 'utf8').split('\n'), readFileSync(file).length, readdirSync(dir), readdirSync(dir, { withFileTypes: true, recursive: true }).filter(e => e.isFile()).map(e => e.name).sort());
  await writeFile(join(dir, 'b'), Buffer.from('x')); await appendFile(join(dir, 'b'), 'y'); say(await readFile(join(dir, 'b'), 'utf8'));
  for await (const line of createInterface({ input: fs.createReadStream(file), crlfDelay: Infinity })) say(line);
  await pipeline(fs.createReadStream(file), new Transform({ transform(c, _, done) { done(null, String(c).toUpperCase()); } }), fs.createWriteStream(join(dir, 'up'))); say(readFileSync(join(dir, 'up'), 'latin1'));
  try { readFileSync(join(dir, 'none')); } catch (e) { say((e as NodeJS.ErrnoException).code, (e as Error).message); }
  fs.unlinkSync(file);
} finally { rmSync(dir, { recursive: true, force: true }); }

const b = Buffer.alloc(16); b.writeUInt32BE(7, 0); b.writeUInt16LE(3, 4); b.writeInt32LE(-5, 8); b[6] = 9;
say(b.readUInt32BE(0), b.readUInt16LE(4), b.readInt32LE(8), b.readUInt8(6), Buffer.concat([b, Buffer.from('é', 'utf8')]).toString('base64'), Buffer.from('YWI=', 'base64').toString(), Buffer.from('6162', 'hex').toString('ascii'), b.subarray(0, 4).equals(b), b.indexOf(9), Buffer.byteLength('é'), Buffer.isBuffer(b), Buffer.compare(b, b), b.slice(1).length, b.toString('hex', 0, 2), new StringDecoder('utf8').write(Buffer.from('é')));
const u = new URL('https://me:pw@example.org:8080/a/b?x=1&y=two#h'); u.searchParams.append('z', 'a b'); u.searchParams.set('x', '2'); say(u.href, u.host, u.pathname, u.hash, u.searchParams.get('y'), [...u.searchParams], new URLSearchParams({ a: '1' }).toString(), URL.canParse('nope'));
const bus = new EventEmitter(); bus.on('e', say); bus.once('e', say); bus.emit('e', 1); bus.off('e', say); say(bus.listenerCount('e')); setImmediate(() => bus.emit('end', 1)); say(await once(bus, 'end'));
say(format('%s %d %j %o', 'a', 1, { b: 2 }, [3]), inspect({ a: [1, { b: new Map([[1, 2]]) }] }, { depth: 4, colors: true }), styleText('red', 'r'), parseArgs({ args: ['-v', '--name', 'n', '--n=3', 'rest'], options: { verbose: { type: 'boolean', short: 'v' }, name: { type: 'string', default: 'd' }, n: { type: 'string' } }, allowPositionals: true }), await promisify((x: number, done: (e: Error | null, v: number) => void) => done(null, x))(4));
for await (const x of Readable.from(['a', 'b'])) say(x); const pass = new PassThrough(); pass.on('data', c => say(String(c))); pass.end('last'); await once(pass, 'end');
assert.equal(1, 1); assert.deepEqual({ a: [1] }, { a: [1] }); assert(true); assert.throws(() => { throw new Error('x'); }, /x/); try { assert.strictEqual(1, 2); } catch (e) { say((e as Error).name, (e as Error).message); }
const stop = new AbortController(); stop.signal.addEventListener('abort', () => say('stop')); stop.abort(); await sleep(1);
say(process.argv.slice(2), process.env.HOME, process.cwd(), process.pid > 0, process.platform, process.version, process.uptime() > 0, process.memoryUsage().rss > 0, process.hrtime.bigint() > 0n, process.stdout.isTTY, performance.now() > began); process.on('exit', c => say(c)); process.nextTick(say, 'tick');
process.stdout.write(`${out.length} facts\n`); process.stderr.write('note\n'); console.time('t'); console.timeEnd('t'); process.exitCode = 0;
