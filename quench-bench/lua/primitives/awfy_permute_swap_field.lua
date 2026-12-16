-- AWFY Permute primitive: swap two slots of an array held in an object field, indices computed per step.
local rounds = tonumber(arg and arg[1]) or 2000000
local self = {v = {}}
for i = 1, 6 do self.v[i] = i end
local n = 6
for r = 1, rounds do
    for i = 1, n do
        local j = (i + r) % n + 1
        local tmp = self.v[i]
        self.v[i] = self.v[j]
        self.v[j] = tmp
    end
end
local s = 0
for i = 1, n do s = s * 7 + self.v[i] end
print(s % 1000000007)
