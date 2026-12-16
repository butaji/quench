
        local fn = function() return 3 end
        rawset(_G, "pcall", fn)
        rawset(_G, "math", fn)
        print(rawget(_G, "pcall") == fn, pcall == fn, _G.pcall == fn)
        print(rawget(_G, "math") == fn, math == fn, _G.math == fn)
        print(pcall(), math())

-- Replacing one pending alias must leave the other holder's value intact.
local loaded = package.loaded
local replacement = {}
rawset(loaded, "table", replacement)
rawset(_G, "utf8", nil)
local m = require("math")
assert(m == loaded.math and math == fn and m.abs(-3) == 3)
assert(loaded.table == replacement and require("table") == replacement)
assert(table ~= replacement and table.concat({"a", "b"}) == "ab")
assert(utf8 == nil and loaded.utf8.len("abc") == 3)
assert(require("utf8") == loaded.utf8 and utf8 == nil)
local co = loaded.coroutine
assert(co == coroutine and co == require("coroutine"))
print(m.floor(2.7), table.concat({"a","b"}), type(co.wrap))
