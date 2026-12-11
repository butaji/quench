-- String-keyed table insert / lookup / sum
local function run_table_hash(n, iters)
  local keys = {}
  for i = 1, n do
    keys[i] = "k_" .. i
  end
  local total = 0
  for iter = 1, iters do
    local t = {}
    for i = 1, n do
      t[keys[i]] = i
    end
    local s = 0
    for i = 1, n do
      s = s + t[keys[i]]
    end
    total = total + s
  end
  return total
end

print(run_table_hash(5000, 20))
