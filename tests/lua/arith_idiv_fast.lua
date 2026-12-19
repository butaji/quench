-- Integer and float floor division and modulo over every sign combination, the zero divisor
-- errors, the i64 extremes, mixed operands, and float // on negatives, -0.0, inf and nan.
local function show(v) return math.type(v) .. ":" .. tostring(v) end
local function try(f, ...)
  local ok, r = pcall(f, ...)
  if ok then return show(r) end
  return "error: " .. tostring(r)
end

-- Integer //: floor toward minus infinity, every sign pair, and exact multiples.
local ints = { 0, 1, -1, 2, -2, 3, -3, 7, -7, 8, -8, 100, -100, 123456789, -123456789 }
for _, a in ipairs(ints) do
  local row = {}
  for _, b in ipairs({ 1, -1, 2, -2, 3, -3, 7, -7, 100, -100 }) do
    row[#row + 1] = tostring(a // b) .. "/" .. tostring(a % b)
  end
  print(a, table.concat(row, " "))
end

-- Integer %: the result takes the sign of the divisor.
print(7 % 3, -7 % 3, 7 % -3, -7 % -3, 6 % 3, -6 % 3, 0 % 5, 0 % -5)

-- Zero divisors: errors for both operators, whatever the dividend.
local zero = 0
print(try(function(a) return a // zero end, 5))
print(try(function(a) return a // zero end, -5))
print(try(function(a) return a % zero end, 5))
print(try(function(a) return a % zero end, 0))
print(try(function(a) return a // 0.0 end, 5))
print(try(function(a) return a % 0.0 end, 5))

-- The 48-bit edge and the i64 extremes: results that leave the unboxed range.
local mn = math.mininteger
local mx = math.maxinteger
print(try(function(a, b) return a // b end, mn, -1))
print(try(function(a, b) return a % b end, mn, -1))
print(try(function(a, b) return a // b end, mn, 1))
print(try(function(a, b) return a % b end, mn, 7))
print(try(function(a, b) return a // b end, mx, -1))
print(try(function(a, b) return a // b end, mx, 2))
print(try(function(a, b) return a % b end, mx, 2))
print(try(function(a, b) return a // b end, mn, 2))
local big = 1 << 47
print(try(function(a, b) return a // b end, big, -1))
print(try(function(a, b) return a // b end, -big, -1))
print(try(function(a, b) return a // b end, -big, 1))
print(try(function(a, b) return a % b end, -big, -1))
print(try(function(a, b) return a // b end, big - 1, -1))
print(try(function(a, b) return a // b end, -big + 1, 1))

-- Mixed integer and float operands.
print(try(function(a, b) return a // b end, 7, 2.0))
print(try(function(a, b) return a // b end, 7.0, 2))
print(try(function(a, b) return a // b end, -7, 2.5))
print(try(function(a, b) return a % b end, 7, 2.0))
print(try(function(a, b) return a % b end, -7.0, 2))
print(try(function(a, b) return a // b end, 1, 3))

-- Float //: floor of the quotient; signs of zero, halves, large and tiny magnitudes.
local floats = { 0.0, -0.0, 0.5, -0.5, 0.25, -0.25, 1.0, -1.0, 2.5, -2.5, 3.75, -3.75,
  0.999999, -0.999999, 1e15, -1e15, 4503599627370496.0, -4503599627370496.0,
  4503599627370497.0, -4503599627370497.0, 1e300, -1e300, 1e-300, -1e-300 }
for _, a in ipairs(floats) do
  local row = {}
  for _, b in ipairs({ 1.0, -1.0, 2.0, -2.0, 0.5, -0.5, 3.0 }) do
    row[#row + 1] = tostring(a // b)
  end
  print(tostring(a), table.concat(row, " "))
end

-- Float // with the special values.
local inf = math.huge
local nan = 0.0 / 0.0
local nz = -0.0
print(tostring(nz // 1.0), tostring(nz // -1.0), tostring(0.0 // -1.0))
print(tostring(inf // 1.0), tostring(-inf // 1.0), tostring(inf // -2.0))
print(tostring(1.0 // inf), tostring(-1.0 // inf), tostring(1.0 // -inf))
print(tostring(nan // 1.0), tostring(1.0 // nan), tostring(inf // inf))
print(tostring(1.0 // 0.0), tostring(-1.0 // 0.0), tostring(0.0 // 0.0 == nan))
print(tostring(5.0 // 0.0), tostring(-5.0 // -0.0), tostring(1e308 // 1e-308))

-- Float % with the special values (runtime path, unchanged).
print(tostring(5.5 % 2.0), tostring(-5.5 % 2.0), tostring(5.5 % -2.0), tostring(-5.5 % -2.0))
print(tostring(1.0 % inf), tostring(-1.0 % inf), tostring(nan % 2.0))

-- Loops that keep the operands in registers across a range of values.
local acc, accm = 0, 0
for i = -50, 50 do
  for _, d in ipairs({ 3, -3, 7, -7 }) do
    acc = acc + i // d
    accm = accm + i % d
  end
end
print(acc, accm)
local facc = 0.0
for i = -50, 50 do facc = facc + (i * 0.75) // 1.5 end
print(tostring(facc))
