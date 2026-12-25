// Reading an empty pipe finishes with one opening of it, also where the heap has no room left for the text: a second opening waits for a writer that never comes.
// The writer (see 39-smoke.qc) opens PIPE again only after this program wrote to DONE.
const { readFileSync, writeFileSync } = require('fs')
const dir = process.argv.at(-1)
for (let i = 1; i <= 6000; i++) {
  if (readFileSync(dir + '/pipe', 'utf8') !== '') throw new Error('text from nowhere')
  writeFileSync(dir + '/done', 'x'.repeat(i % 9) + '\n')
}
console.log('js empty pipe ok')
