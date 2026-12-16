local function two() return 1, 2 end
local function none() end
local a, b, c = two()
print(a, b, c)
print(two(), two())
print((two()))
local t = {two(), two()}
print(#t, t[1], t[2], t[3])
print(none())
print(select('#', none()), select('#', nil, nil))
local p, q = 1, 2
p, q = q, p
print(p, q)
local i = 1
local arr = {}
i, arr[i] = i + 1, 20
print(i, arr[1], arr[2])
local function many() return 1, nil, 3, nil end
print(select('#', many()))
