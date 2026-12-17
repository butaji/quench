const optional = typeof scriptArgs !== 'undefined' ? scriptArgs[1] : process.argv[2];
console.log(optional ? 26 : 24);
