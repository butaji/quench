local function f(x) while true do return x end end for _,x in ipairs{"break","return","normal","error","yield"} do assert(f(x)==x) end print("ok")
