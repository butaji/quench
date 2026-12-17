local function load(name, value)
    name = string.gsub(name, "^%./", "")
    if name == "cd" then return value end
    return 0
end
print(load("./cd", arg[1] and 26 or 24))
