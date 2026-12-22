local function f() return 1+f() end for i=1,40 do assert(not pcall(f)) end print("ok")
