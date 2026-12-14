var fields = {};
fields.left = "left";
fields.right = process.argv.length;
function get(record, key) {
  return record[key];
}
function read(key) {
  return get(fields, key);
}
console.log(read("left"), read("right"));
