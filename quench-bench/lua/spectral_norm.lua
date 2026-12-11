-- Spectral norm of a truncated infinite matrix A(i, j).
local function A(i, j)
  local ij = i + j - 1
  return 1.0 / (ij * (ij - 1) // 2 + i)
end

local function mul_Av(n, v, out)
  for i = 1, n do
    local s = 0.0
    for j = 1, n do
      s = s + A(i, j) * v[j]
    end
    out[i] = s
  end
end

local function mul_Atv(n, v, out)
  for i = 1, n do
    local s = 0.0
    for j = 1, n do
      s = s + A(j, i) * v[j]
    end
    out[i] = s
  end
end

local function mul_AtAv(n, v, out, tmp)
  mul_Av(n, v, tmp)
  mul_Atv(n, tmp, out)
end

local N = 700
local u, v, tmp = {}, {}, {}
for i = 1, N do
  u[i] = 1.0
end
for _ = 1, 10 do
  mul_AtAv(N, u, v, tmp)
  mul_AtAv(N, v, u, tmp)
end

local vBv, vv = 0.0, 0.0
for i = 1, N do
  vBv = vBv + u[i] * v[i]
  vv = vv + v[i] * v[i]
end
print("n = " .. N)
print(string.format("spectral norm = %.9f", math.sqrt(vBv / vv)))
