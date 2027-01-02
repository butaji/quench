-- DeltaBlue: which way may a constraint go? Strengths are objects with a number, marks say what was visited, the answer is a word.
local Strength = {}
function Strength:stronger (other) return self.value < other.value end
function Strength:weaker (other) return self.value > other.value end
function Strength.weakest (a, b) if b:weaker(a) then return b end return a end
local strengths = {}
for i = 1, 7 do strengths[i] = setmetatable({value = i}, {__index = Strength}) end
local Binary = {}
function Binary:choose (mark)
  if self.v1.mark == mark then
    if self.v2.mark ~= mark and self.strength:stronger(self.v2.walk) then self.direction = 'forward' else self.direction = nil end
  elseif self.v2.mark == mark then
    if self.v1.mark ~= mark and self.strength:stronger(self.v1.walk) then self.direction = 'backward' else self.direction = nil end
  elseif self.v1.walk:weaker(self.v2.walk) then
    if self.strength:stronger(self.v1.walk) then self.direction = 'backward' else self.direction = nil end
  elseif self.strength:stronger(self.v2.walk) then
    self.direction = 'forward'
  else
    self.direction = 'backward'
  end
end
function Binary:is_satisfied () return self.direction ~= nil end
function Binary:output () if self.direction == 'forward' then return self.v2 end return self.v1 end
function Binary:input () if self.direction == 'forward' then return self.v1 end return self.v2 end
-- AT RUN TIME
local all, last = {}, {mark = 0, walk = strengths[1]}
for i = 1, 64 do
  local next = {mark = 0, walk = strengths[i * 5 % 7 + 1]}
  all[i] = setmetatable({v1 = last, v2 = next, strength = strengths[i * 3 % 7 + 1], direction = nil}, {__index = Binary})
  last = next
end
local n = 0
for r = 1, tonumber(arg[1]) do
  for i = 1, 64 do
    local c = all[i]
    c:choose(r)
    if c:is_satisfied() then
      local out = c:output()
      out.mark = r
      n = n + Strength.weakest(c.strength, c:input().walk).value
    end
  end
end
print(n)
