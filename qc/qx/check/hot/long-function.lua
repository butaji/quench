local lines = {"local t = {} local function f(a) t[a] = a; return a * 1.5 end local function g(x) "}
for i = 1, 32 do lines[i + 1] = "assert(f(" .. i % 7 .. ") ~= nil); x = f(x) " end
load(table.concat(lines) .. "return x end g(1)")()
print("ok")
