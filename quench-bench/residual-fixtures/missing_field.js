var row = {};
if (process.argv[2]) row.value = "present";
if (process.argv[3]) row.value = null;
console.log(row.value);
if (row.value === undefined) console.log("undefined only");
if (row.value === null) console.log("null only");
if (row.value == null) console.log("absent");
