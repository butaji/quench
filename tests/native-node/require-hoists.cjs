console.log('before declaration', require());
function require() { return 'local'; }
function nested() { function require() { return 'nested'; } return require(); }
console.log('after declaration', require(), nested());
