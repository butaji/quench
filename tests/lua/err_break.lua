-- break outside a loop of its function is a compile-time error; inside a loop it is fine.
print(load("break", "=b1"))
print(load("local x = 1 if x then break end", "=b2"))
print(load("while true do local f = function() break end end", "=b3"))
print(load("for i = 1, 2 do break end", "=b4") ~= nil)
print(load("repeat break until true", "=b5") ~= nil)
print(load("while true do if true then break end end", "=b6") ~= nil)
print(load("do break end", "=b7"))
