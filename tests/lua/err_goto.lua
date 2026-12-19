-- goto and labels: a goto needs a visible label of its function, a label is not repeated in an
-- enclosing block, and a forward jump may not enter the scope of a local (unless the label ends
-- its block).
print(load("goto nowhere", "=g1"))
print(load("::a:: ::a::", "=g2"))
print(load("goto f; local a; ::f:: print(a)", "=g3"))
print(load("do goto out end ::out:: print('ok')", "=g4") ~= nil)
print(load("local i = 0 ::top:: i = i + 1 if i < 3 then goto top end", "=g5") ~= nil)
print(load("for i = 1, 3 do if i == 2 then goto continue end local x = i ::continue:: end", "=g6") ~= nil)
print(load("::a:: do ::a:: end", "=g7"))
print(load("local function f() goto out end ::out::", "=g8"))
print(load("do ::a:: end ::a::", "=g9") ~= nil)
print(load("goto f; do ::f:: end", "=g10"))
print(load("repeat goto f; local a ::f:: until a", "=g11"))
print(load("goto f; local a ::f::", "=g12") ~= nil)
