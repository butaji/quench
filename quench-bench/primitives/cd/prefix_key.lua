local function load(name, value)
    name = string.gsub(name, "^%./", "")
    local registry = { cd = value }
    return registry[name]
end
print(load("./cd", arg[1] and 26 or 24))
