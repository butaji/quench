let record = {},
  key = "count";
record[key] = process.argv.length;
record.offset = 40;
console.log(record.count + record.offset, record[key]);
