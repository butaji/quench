local ran = 0
local function churn()
  local t = {}
  for i=1,50000 do t[i] = {i} end
  assert(#t == 50000)
end
churn()
local function register()
  local mt = {__gc=function() ran=ran+1 end}
  local x = setmetatable({},mt)
  setmetatable(x,mt)
end
register()
for i=1,6 do churn() end
assert(ran==1, "automatic finalization count "..ran)
print("ok")
