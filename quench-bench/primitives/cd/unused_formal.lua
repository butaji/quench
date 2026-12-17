local function initialize(module, exports)
    local function factory() end
    exports.create = factory
end
local record = { exports = {} }
initialize(record, record.exports)
print(record.exports.create and (arg[1] and 26 or 24) or 0)
