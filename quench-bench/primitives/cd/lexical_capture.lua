local modules, loaded = {}, {}
local function lookup(name) return loaded[name] or modules[name] end
print(arg[1] and 26 or 24)
