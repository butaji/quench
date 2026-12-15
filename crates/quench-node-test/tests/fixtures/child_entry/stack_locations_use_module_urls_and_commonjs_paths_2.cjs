import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import helper from './capture.cjs';
function caller() { return helper.capture(); }
const sites = caller();
const own = sites.find(site => site.getFunctionName() === 'caller');
const common = sites.find(site => site.getFunctionName() === 'capture');
assert.equal(own.getFileName(), import.meta.url);
assert.equal(common.getFileName(), fileURLToPath(new URL('./capture.cjs', import.meta.url)));
assert(own.toString().includes(import.meta.url));
assert(common.toString().includes(common.getFileName()));
console.log('stack-source-identities');
