function initialize(module, exports) {
    function factory() {}
    exports.create = factory;
}
const record = { exports: {} };
initialize(record, record.exports);
console.log(record.exports.create ? (process.argv[2] ? 26 : 24) : 0);
