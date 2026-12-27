require "tests.lib.rest" -- Local keys combined with integer literals must keep normal Lua arithmetic
-- and indexing semantics, including when the key is not a plain number.
local values = { [4] = "four", [5] = "five", [6] = "six" }
local key = 5
assert(values[key - 1] == "four")
assert(values[key + 1] == "six")
values[key - 1] = "FOUR"
values[key + 1] = "SIX"
assert(values[4] == "FOUR" and values[6] == "SIX")

local float_key = 4.5
assert(({[5.5] = "fraction"})[float_key + 1] == "fraction")
local numeric_string = "4"
assert(values[numeric_string + 1] == "five")
values[numeric_string + 2] = "FIVE"
assert(values[6] == "FIVE")

local events = {}
local metakey = setmetatable({}, {
    __add = function(_, amount)
        events[#events + 1] = "add" .. amount
        return 12
    end,
    __sub = function(_, amount)
        events[#events + 1] = "sub" .. amount
        return 11
    end,
})
local proxy = setmetatable({}, {
    __index = function(_, index)
        events[#events + 1] = "get" .. index
        return index * 2
    end,
    __newindex = function(_, index, value)
        events[#events + 1] = "set" .. index .. "=" .. value
    end,
})
assert(proxy[metakey + 2] == 24)
proxy[metakey - 1] = 7
assert(table.concat(events, ",") == "add2,get12,sub1,set11=7")

local bad_add = setmetatable({}, {__add = function() error("add failed") end})
local bad_sub = setmetatable({}, {__sub = function() error("sub failed") end})
assert(not pcall(function() return proxy[bad_add + 1] end))
assert(not pcall(function() proxy[bad_sub - 1] = 3 end))

local table_calls = 0
local function get_proxy()
    table_calls = table_calls + 1
    return proxy
end
local numeric_key = 3
assert(get_proxy()[numeric_key + 1] == 8)
get_proxy()[numeric_key - 1] = 9
assert(table_calls == 2)
local stride = 2
assert(values[key - stride + 1] == "FOUR")
assert(values[key + stride - 1] == "FIVE")
local multiply = 3
assert(values[multiply * 2] == "FIVE")
local wrapped = {}
local hi, lo = math.maxinteger, math.mininteger
wrapped[hi + 1] = true
wrapped[lo - 1] = false
assert(wrapped[lo] == true and wrapped[hi] == false)
print("Lua index offsets ok")
