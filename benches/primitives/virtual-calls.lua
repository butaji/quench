local function class(go)
  local c = {go = go}
  c.__index = c
  return c
end

local classes = {
  class(function(self, x) return x + self.a end),
  class(function(self, x) return x - self.a end),
  class(function(self, x) return x * 3 % 1021 end),
  class(function(self, x) self.a = x % 7 return x end),
}

local objects, x = {}, 1
for i = 1, 64 do objects[i] = setmetatable({a = i}, classes[(i * 7 + math.floor(i / 5)) % 4 + 1]) end
for r = 1, tonumber(arg[1]) do
  for i = 1, 64 do x = objects[i]:go(x) end
end
print(x)
