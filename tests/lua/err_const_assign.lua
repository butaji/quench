-- Assigning to a <const> local is a compile-time error: load refuses the chunk before any of it
-- runs, also inside an uncalled function, and a local shadowing the constant is assignable.
print(load("print('ran') local y <const> = 2; y = 3", "=c1"))
print(load("local function f() local y <const> = 1; function g() y = 2 end end", "=c2"))
print(load("local x <const> = 1; do local x = 5; x = 6 end", "=c3") ~= nil)
print(load("local x <const> = 1; local function h() return function() x = 2 end end", "=c4"))
print(load("local a, b <const> = 1, 2; a = 3; b = 4", "=c5"))
print(load("local x <const> = 1\nlocal t = {}\nt.x = x\nx = 2", "=c6"))
print(load("local x <const> = 1; for x = 1, 2 do end", "=c7") ~= nil)
print(load("local x <const> = 1; x, y = 2, 3", "=c8"))
