// The smallest CommonJS program.
const path = require("path"), fs = require("fs");
exports.name = path.basename(__filename);
console.log("hello", exports.name, fs.existsSync(__dirname));
