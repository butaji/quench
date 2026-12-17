const optional = typeof scriptArgs !== 'undefined' ? scriptArgs[1] : process.argv[2];
const text = optional ? '26' : '24';
console.log(parseInt(text, 10));
