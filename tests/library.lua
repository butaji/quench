-- The library, compared with what Lua 5.4.6 printed (library.txt). The loop ends what aot does ahead.
for i=1,#arg+1 do end
local function f0(...) do print(rawequal(1,1.0),rawequal("a","a"),rawlen({1,2}),rawlen("abc"),rawget({5},1),rawget(setmetatable({},{__index={x=1}}),"x")) end end f0(...)
local function f1(...) do local t=setmetatable({},{__newindex=error}) rawset(t,"a",1) rawset(t,1,2) print(t.a,t[1]) end end f1(...)
local function f2(...) do print(select("#",1,nil,nil),select(2,"a","b","c"),select(-1,"a","b")) end end f2(...)
local function f3(...) do print(pcall(select,0)) print(pcall(select,-5,1)) end end f3(...)
local function f4(...) do for i,v in ipairs{1,2,nil,4} do print(i,v) end end end f4(...)
local function f5(...) do for k,v in pairs{10,20,x=1} do print(k,v) end end end f5(...)
local function f6(...) do print(ipairs{} == ipairs{}, pairs{} == next) end end f6(...)
local function f7(...) do local p=setmetatable({},{__pairs=function(t) return function(_,k) if not k then return 1,2 end end,t,nil end}) for k,v in pairs(p) do print(k,v) end end end f7(...)
local function f8(...) do print(getmetatable("").__index==string, getmetatable(setmetatable({},{__metatable="x"})), getmetatable(1)) end end f8(...)
local function f9(...) do print(tonumber("10",2),tonumber("ff",16),tonumber("zz",36),tonumber(" -7 ",8),tonumber("8",8),tonumber("1e1"),tonumber("abc"),tonumber(""),tonumber("0x"),tonumber("7fffffffffffffff",16)) end end f9(...)
local function f10(...) do print(xpcall(function(a,b) return a+b end,print,1,2)) print(xpcall(function() error("x",0) end,function(m) return m.."!" end)) end end f10(...)
local function f11(...) do print(type(collectgarbage("count")),collectgarbage(),1,collectgarbage("isrunning")) end end f11(...)
local function f12(...) do print(pcall(setmetatable,1,{})) print(pcall(rawset,1,2,3)) end end f12(...)
local function f13(...) do print(load("return ...")(1,2)) print(load("x=",'=c')) print(load("return x","n","t",{x=5})()) local n=0 print(load(function() n=n+1 return ({"return ","1+1"})[n] end)()) end end f13(...)
local function f14(...) do print(("x"):rep(3),("ab"):rep(3,","),("x"):rep(0),("x"):rep(-1),(""):rep(5),("a"):rep(1,"zz"),(""):rep(3,"-"),(""):rep(2,"-")) end end f14(...)
local function f15(...) do print(("hello"):len(),("hello"):upper(),("HeLLo"):lower(),("hello"):reverse(),("a"):reverse(),(""):reverse(),("a"):upper()) end end f15(...)
local function f16(...) do print(("hello"):byte(),("hello"):byte(2),("hello"):byte(2,4),("hello"):byte(10),("hello"):byte(-1),("hello"):byte(0)) end end f16(...)
local function f17(...) do print(string.char(72,105),string.char(),string.char(65),#string.char(0,1,2)) print(pcall(string.char,256)) print(pcall(string.char,-1)) end end f17(...)
local function f18(...) do print(("hello world"):find("wor"),("hello world"):find("o",6),("hello"):find("l+"),("hello"):find(""),("hello"):find("",10),("hello"):find("",6),("a.b"):find(".",1,true),("a.b"):find("%.")) end end f18(...)
local function f19(...) do print(("hello"):find("(l)(l)"),("hello"):find("()ll()"),("hello"):find("xyz"),("hello"):find("^h"),("hello"):find("^e"),("hello"):find("o$"),("hello"):find("l",-2)) end end f19(...)
local function f20(...) do print(("key = value"):match("^(%w+)%s*=%s*(%w+)$"),("2024-01-02"):match("(%d+)-(%d+)-(%d+)"),("  trim  "):match("^%s*(.-)%s*$").."|",("abc"):match("b"),("abc"):match("()b"),("[[x]]"):match("%[%[(.-)%]%]")) end end f20(...)
local function f21(...) do print(("THE (quick) fox"):find("%((%a+)%)"),("f(a(b)c)d"):match("%b()"),("THE (quick) fox"):gsub("%f[%a]%a+",string.lower),("aa bb aa"):match("(%a+) .- %1")) end end f21(...)
local function f22(...) do print(("hello world"):gsub("o","0"),("hello"):gsub("","-"),("hello"):gsub("l","L",1),("hello"):gsub("(h)(e)","%2%1"),("hello"):gsub("%w","%0%0"),("abc"):gsub("b","%%")) end end f22(...)
local function f23(...) do print(("$name is $age"):gsub("%$(%w+)",{name="Bob",age=42}),("abc"):gsub("%w",{a=1,b=false}),("abc"):gsub("%w",function(c) if c=="b" then return "X" end end),("abc"):gsub("^a","x"),("aaa"):gsub("^a","x")) end end f23(...)
local function f24(...) do print(pcall(string.gsub,"abc","b","%2")) print(pcall(string.gsub,"abc","(","x")) print(pcall(string.gsub,"abc","%","x")) print(pcall(string.gsub,"abc","[a","x")) print(pcall(string.gsub,"abc","b",true)) print(pcall(string.gsub,"abc","b","%x")) end end f24(...)
local function f25(...) do print(pcall(string.rep)) print(pcall(string.find,"a","%f")) print(pcall(string.match,"a","%b")) print(pcall(string.gsub,"a","a",function() return {} end)) print(pcall(string.find,"a",")")) print(pcall(string.find,"a","%1")) end end f25(...)
local function f26(...) do for w in ("one two  three"):gmatch("%a+") do io.write(w,";") end print() for k,v in ("a=1, b=2"):gmatch("(%w+)=(%w+)") do io.write(k,v,";") end print() for a in ("abc"):gmatch("") do io.write("x") end print() end end f26(...)
local function f27(...) do print(("x^2"):find("^",1,true),("a-b"):gsub("%-","+"),("a[b]c"):match("[%]]"),("a]c"):match("[]]"),("a^c"):match("[%^]"),("a-c"):match("[a%-]+"),("az09"):match("[a-z0-9]+"),("AZ_"):match("[^a-z]+"),("\n\t x"):match("%s+x")=="\n\t x") end end f27(...)
local function f28(...) do print(("%d"):format(3.0),("%5d|%-5d|%05d|%+d"):format(1,2,3,4),("%x %X %o"):format(255,255,8),("%c%c"):format(65,66),("%s %s"):format(nil,true),("%10s|%-10s|%.2s"):format("a","b","cde")) end end f28(...)
local function f29(...) do print(("%e %.3e %E"):format(1234.5,0.00012,1e100),("%g %g %G"):format(1e20,0.1,1e-10),("%a %a %a"):format(1,0.5,-3.25),("%.3f %10.2f %-10.2f|"):format(1/3,2.5,2.5),("%i"):format(5),("%e"):format(0)) end end f29(...)
local function f30(...) do print(("%q"):format('a\n"b"\\\0c\r1'),("%q %q %q"):format(1,1.5,math.mininteger),("%q"):format(1/0)) print(pcall(string.format,"%y",1)) print(pcall(string.format,"%d",1.5)) print(pcall(string.format,"%d","x")) end end f30(...)
local function f31(...) do local t={1,2,3} table.insert(t,4) table.insert(t,1,0) table.insert(t,3,"m") print(table.concat(t,",")) print(table.remove(t),table.remove(t,1),table.remove(t,2),#t,table.concat(t,"-")) end end f31(...)
local function f32(...) do print(table.remove({}),#{},pcall(table.remove,{1,2},7)) print(pcall(table.insert,{1},5,2)) print(pcall(table.insert,{1})) print(pcall(table.insert,{},1,2,3)) end end f32(...)
local function f33(...) do local t={1,2,3} print(table.remove(t,4),table.remove(t,3),#t) local e={} print(table.remove(e,0),table.remove(e,#e)) end end f33(...)
local function f34(...) do print(table.unpack({1,2,3})) print(table.unpack({1,2,3},2)) print(table.unpack({1,2},1,3)) print((table.unpack({}))) print(table.pack(1,nil,3).n,table.pack().n) print(pcall(table.unpack,{},1,1e8)) end end f34(...)
local function f35(...) do print(table.concat({1,2.5,"x"},", ",2,3),table.concat({}),table.concat({"a"},"x"),pcall(table.concat,{1,{},3})) print(pcall(table.concat,{1,2},",",1,3)) end end f35(...)
local function f36(...) do print(table.concat(table.move({1,2,3},1,3,2),","),table.concat(table.move({1,2,3},2,3,1),","),table.concat(table.move({1,2,3},1,3,1,{}),",")) end end f36(...)
local function f37(...) do local t={5,2,8,1,9,3} table.sort(t) print(table.concat(t," ")) table.sort(t,function(a,b) return a>b end) print(table.concat(t," ")) local s={"pear","apple","fig"} table.sort(s) print(table.concat(s," ")) end end f37(...)
local function f38(...) do print(pcall(table.sort,{3,1,2,4,5},function() return true end)) print(pcall(table.sort,{1,"a"})) print(pcall(table.sort,{1,2},5)) end end f38(...)
local function f39(...) do local t={} for i=1,500 do t[i]={k=(i*7919)%50,i=i} end table.sort(t,function(a,b) return a.k<b.k end) local h=0 for i=1,500 do h=(h*31+t[i].i)%1000003 end print(h) end end f39(...)
local function f40(...) do local t={} for i=1,2000 do t[i]=i end table.sort(t,function(a,b) return a>b end) print(t[1],t[2000]) table.sort(t) print(t[1],t[1000],t[2000]) end end f40(...)
local function f41(...) do print(math.ceil(1.5),math.ceil(-1.5),math.ceil(3),math.floor(-1.5),math.max(1,2.5),math.min(3,1,2),math.min(1.5,2),math.huge,-math.huge,math.pi,math.maxinteger,math.mininteger) end end f41(...)
local function f42(...) do print(math.tan(1),math.asin(1),math.acos(0),math.atan(1),math.atan(1,2),math.atan(-1,-1),math.atan(0,-1),math.atan(1,0),math.exp(1),math.log(10),math.log(8,2),math.log(1000,10),math.log(100,3),math.log(0)) end end f42(...)
local function f43(...) do print(math.asin(0.3),math.acos(0.3),math.atan(0.3),math.atan(0.5),math.atan(1.2),math.atan(3),math.atan(1e10),math.asin(-0.9),math.acos(-0.9),math.exp(-1),math.exp(0.5),math.exp(20),math.log(2),math.log(0.1),math.sin(100),math.cos(100),math.tan(-2)) end end f43(...)
local function f44(...) do print(math.fmod(7,3),math.fmod(-7,3),math.fmod(7,-3),math.fmod(5.5,2),math.fmod(-5.5,2),math.fmod(1,math.huge),pcall(math.fmod,1,0)) print(math.modf(3.7),math.modf(-3.7),math.modf(5),math.modf(1/0)) end end f44(...)
local function f45(...) do print(math.tointeger(3.0),math.tointeger(3.5),math.tointeger("8"),math.tointeger({}),math.type(1),math.type(1.0),math.type("1"),math.ult(1,-1),math.deg(math.pi),math.rad(180),1) end end f45(...)
local function f46(...) do math.randomseed(42) print(math.random(1,100),math.random(10),math.random(),math.random(0),math.random(-5,5),math.random(math.mininteger,math.maxinteger)) print(pcall(math.random,2,1)) print(pcall(math.random,0.5)) end end f46(...)
local function f47(...) do math.randomseed(3.0) print(math.random(1000000)) math.randomseed(1,2) print(math.random(1000000)) print(pcall(math.floor,"x")) print(pcall(math.floor)) print(math.abs(-5),math.abs(math.mininteger)) end end f47(...)
local function f48(...) do print(os.time{year=2024,month=2,day=30,hour=0},os.date("!%Y-%m-%d %H:%M:%S",0),os.date("!%c",86400*400),os.date("!%x %X %p %j %U %W %V %G %a %A %b %B %d %y",1e9//1|0)) local d=os.date("!*t",1234567890) print(d.year,d.month,d.day,d.hour,d.min,d.sec,d.wday,d.yday,d.isdst) end end f48(...)
local function f49(...) do for i=0,3000,37 do io.write(os.date("!%V%G%U%W%u%w ",i*86400*3)) end print() print(pcall(os.time,{year=2000})) print(os.difftime(5,3),os.getenv("NOPE"),type(os.getenv("PATH")),os.setlocale(),type(os.time()),type(os.tmpname())) end end f49(...)
local function f50(...) do local n=os.tmpname() local f=io.open(n,"w") print(f:write("line1\nline2\n",3," ",4.5,"\nlast")==f) f:close() for l in io.lines(n) do io.write("[",l,"]") end print() local f=io.open(n) print(f:read("l","L","n","n")) print(f:read("a")) print(f:read("a"),f:read("l"),f:read(0)) print(f:seek("set",2),f:read(3),f:seek("cur"),f:seek("end")) f:close() print(io.type(f),io.type(io.stdout),io.type(1),pcall(f.read,f)) print(os.remove(n)) print(os.remove("/nope/x")) print(io.open("/nope/x")) end end f50(...)
local function f51(...) do print(type(io.stdout),tostring(io.stdout):sub(1,6),pcall(io.open,"x","q")) print(pcall(io.lines,"/nope")) local n=os.tmpname() local f=io.open(n,"a+") f:write("abc") f:seek("set") print(f:read(2),f:read(5),f:read(1)) f:close() f=io.open(n,"r+") f:write("X") f:close() f=io.open(n,"rb") print(f:read("*a")) os.remove(n) end end f51(...)
local function f52(...) do print(utf8.char(72,228,8364,0x1F600),utf8.len("häß€"),utf8.codepoint("häß",1,-1)) for p,c in utf8.codes("aä€") do io.write(p,":",c," ") end print() print(utf8.offset("aä€x",3),utf8.offset("aä€x",-1),utf8.offset("aä€x",5),utf8.offset("aä€x",6),utf8.len("\xff"),#utf8.charpattern) for c in ("aä€"):gmatch(utf8.charpattern) do io.write(c,"|") end print() print(pcall(utf8.codepoint,"\xff")) end end f52(...)
local function f53(...) do print(string.pack("i4",100):byte(1,-1)) print(string.pack(">I2 <I2 s1 z",1,2,"ab","cd"):byte(1,-1)) print(string.unpack("<i2 >i2 z",string.pack("<i2 >i2 z",-2,-3,"hey"))) print(string.packsize("i4 i8 !8 i1 i8"),string.unpack("f",string.pack("f",1.5)),string.unpack("d",string.pack("d",math.pi))) print(pcall(string.pack,"i1",200)) print(string.unpack("i16",string.pack("i16",-5))) print(pcall(string.unpack,"i4","abc")) end end f53(...)
local function f54(...) do print(debug.traceback("m"):sub(1,18),type(debug.getinfo(1)),package.loaded.string==string,package.loaded._G==_G,type(package.path),type(_G.require)) end end f54(...)
local function f55(...) do print(next({}),next({7}),pcall(next,{},"x"),type(next),rawequal(t,nil)) print(#arg,arg[0]~=nil) print(tostring(nil),tostring(1e15),tostring(-0.0),tostring(1e100),2^53,1e14) end end f55(...)
local function f56(...) do print(string.format("%-5s|%5s|%5.1f|%s",1,2.5,3.14159,{} ~= nil)) print(("a,b,,c"):gsub(",",";")) print(("abc"):sub(-2),("abc"):sub(2,-2),("abc"):sub(0),("abc"):sub(5)) print(#("x"):rep(1000,"ab")) end end f56(...)
local function f57(...) do print(string.format("%s",setmetatable({},{__tostring=function() return "T" end})),#table.pack(("x"):byte(1,-1))) print(tostring(print):sub(1,9)) print(pcall(string.len)) print(("5"+1),"10"/2) end end f57(...)
local function f58(...) do print(pcall(error)) print(pcall(error,nil)) print(select(2,pcall(error,"m",0))) print(pcall(string.rep,"x",1e10)) print(math.floor(2^31+0.5),math.floor(-0.0),7//0.0,-7%math.huge) end end f58(...)
do
  local function many(...) return ... end
  local keys = {[print]=1, [select]=2, [many]=3}
  local keep = {}
  for i = 1, 4000 do keep[i] = {i} end
  assert(keys[print] == 1 and keys[select] == 2 and keys[many] == 3)
end
do
  local t = setmetatable({}, {__index = function(_, k) collectgarbage() return k end})
  local a, b = table.unpack(t, math.maxinteger - 1, math.maxinteger)
  assert(a == math.maxinteger - 1 and b == math.maxinteger)
  local x, y, z = table.unpack({1, 2, 3, 4}, 2, 4)
  assert(x == 2 and y == 3 and z == 4)
end

-- One-byte results must still compare and index by their byte, including NUL.
for i = 0, 255 do
  local c = string.char(i)
  local t = {[c] = i}
  assert(t[table.concat({"", c, ""})] == i and table.concat({"", ""}, c) == c)
end

do
  local m = {__eq = function(a,b) return a.id < b.id end}
  local a,b = setmetatable({id=1},m), setmetatable({id=2},m)
  assert((nil or a) == b and b ~= a and "x" ~= a and nil ~= b)
  assert(string.sub("abc", "-2", "-2") == "b" and string.sub("abc", 0, 0) == "")
end
-- A mismatch at the last byte can select a candidate whose first byte is wrong.
do
  local p = "aaaaaaab"
  local s = "aaaaaaax" .. "zaaaaaab" .. "a" .. p
  assert(string.find(s, p, 1, true) == 18)
  assert(string.find(s, p, 19, true) == nil)
  assert(string.find("aaa\0aaa\0b", "aaa\0b", 1, true) == 5)
end
do
  local function check(s, p, expected, count, limit)
    local out, n = string.gsub(s, p, "", limit)
    assert(out == expected and n == count)
  end
  check(",,,,", ",", "", 4)
  check("", ",", "", 0)
  check("abc", ",", "abc", 0)
  check(",abcdefg,h,,,,", ",", "abcdefgh", 6)
  check("a\0b\0c", "\0", "abc", 2)
  check("a,,b", ",", "a,b", 1, 1)
  check("a.b", ".", "", 3)
end
-- What the test suite of Lua 5.4.6 found.
do
  local function said(f, ...) local r = table.pack(pcall(f, ...)) for i = 1, r.n do r[i] = tostring(r[i]):gsub("^[%w./]*:%d+: ", "") end print(table.concat(r, "\t")) end
  said(tonumber) said(tostring) said(type) said(math.type) said(rawequal, 1) said(pcall) said(xpcall, print) said(assert) said(math.max)
  said(math.random, 1, 2, 3) said(rawlen, 5) said(load) said(load, "return 1", "n", "b") said(load, "\27Lua", "n", "t") said(load, "x=[=") said(load, "\1")
  said(load, function() error("boo", 0) end) said(load("return x", "n", "t", {x = 7}))
  said(table.insert, {}, 1, 2, 3) said(table.unpack, setmetatable({}, {__len = function() return 1.5 end})) said(utf8.codes, "\x80")
  said(string.format, "%0123d", 1) said(string.format, "%.20s|%5s|%-5d|%+.3d|%#x|%q", "abc", "d", 3, 4, 255, 0.1) said(string.format, "%q", {})
  said(string.format, "%.3a|%5.1f|%#.0f|%i", 1, 2.25, 3, 4)
  said(setmetatable({}, {__name = "My", __index = error})) said(math.floor, setmetatable({}, {__name = "My"}))
  print(tonumber("  +1Z ", 36), tonumber("+ 1", 10), ("a\0b"):find("%z"), ("a\0b"):gsub("%Z", "."))
  print(utf8.offset("alo", 0), utf8.offset("", 0), (string.gsub("abc", "%w", {b = false, c = "x"})), string.gsub("abc", "^b", "x"))
  print(string.pack("i9", -2):byte(1, -1)) print(string.pack(">I9", -2):byte(1, -1)) print(string.unpack("i16", string.pack("i16", -7)))
  said(string.unpack, "<I9", ("\xff"):rep(9)) said(string.packsize, "c99999999999999999999") said(string.packsize, ("c268435456"):rep(8))
  print((-10) ^ 10000, (-10) ^ -10001, 2 ^ -1074, 10 ^ -320 > 0, (-2) ^ 1025, (-1 / 0) ^ 3, (-8) ^ (1 / 3) ~= (-8) ^ (1 / 3))
  print(table.remove({[0] = "ban"}), table.remove({}, 0), table.remove({1, 2}, 3))
  said(function() local t = {} for i = 1, 3, {} do t[i] = i end end)
  for _, v in ipairs{1, 2} do local t = {} for i = 1, v + 2 do t[i] = v end print(#t, t[1], t[v + 2]) end
  print(xpcall(error, function(m) if m == "a" then error("b", 0) end return m, 2 end, "a")) print(xpcall(error, function(m) error(m, 0) end, "a"))
end
-- Coroutines close what is theirs in themselves, after an error too, and handlers come first.
do
  local function later(f) return setmetatable({}, {__close = f}) end
  local co co = coroutine.create(function()
    local x <close> = later(function(_, e) print("x", e, coroutine.running() == co, pcall(coroutine.close, co)) end) coroutine.yield(1) end)
  print(coroutine.resume(co)) print(coroutine.close(co)) print(coroutine.status(co), coroutine.close(co))
  co = coroutine.create(function()
    local x <close> = later(function(_, e) print("x", e) error("second", 0) end)
    local y <close> = later(function(_, e) print("y", e) coroutine.yield() end) error("first", 0) end)
  print(coroutine.resume(co)) print(coroutine.status(co), coroutine.resume(co)) print(coroutine.close(co)) print(coroutine.close(co))
  co = coroutine.create(function() pcall(function() local x <close> = later(function(_, e) print("in", e) end) coroutine.yield(5) end) print("never") end)
  print(coroutine.resume(co)) print(coroutine.close(co))
  print(xpcall(function() local x <close> = later(function(_, e) print("c", e) error("e2", 0) end) error("e1", 0) end, function(m) print("h", m) return "H" .. m end))
end
do
-- The collector, as far as a program sees it.
  local made = {}
  local weak, both, keys = setmetatable({}, {__mode = "v"}), setmetatable({}, {__mode = "kv"}), setmetatable({}, {__mode = "k"})
  for i = 1, 20 do weak[i] = {} both[{}] = i keys[{}] = i end
  local held = {} weak.held = held keys[held] = "value"
  for i = 1, 20 do setmetatable({}, {__gc = function() made[#made + 1] = "dead" end}) end
  collectgarbage() local after = {} collectgarbage()
  local n, m, k = 0, 0, 0
  for _ in pairs(weak) do n = n + 1 end for _ in pairs(both) do m = m + 1 end for _ in pairs(keys) do k = k + 1 end
  print("weak", n < 5, m < 5, k < 5, weak.held == held, keys[held], made[1])
  collectgarbage("stop") print(collectgarbage("isrunning")) collectgarbage("restart") print(collectgarbage("isrunning"))
  print(collectgarbage("incremental"), collectgarbage("generational"), collectgarbage("incremental"))
-- A handler sees the error where it happens, and its own errors too.
print(xpcall(function() error("inner") end, function(e) return "handled: " .. tostring(e):gsub("^.-: ", "") end))
print(select(1, xpcall(error, function() error("again") end)))
print(pcall(xpcall, function() error({}) end, type))
-- Metatables of values that are no objects.
debug.setmetatable(10, {__index = function(a, b) return a + b end, __call = function(a, b) return a * b end, __len = function(a) return -a end})
print((10)[3], (2)(4), #5) debug.setmetatable(10, nil) print((pcall(function() return (1)[1] end)))
debug.setmetatable(nil, {__index = function() return "nothing" end}) print((nil).x) debug.setmetatable(nil, nil) print((pcall(function(a) return a.x end)))
local function two() return 1, 2 end print(#{two(),}, #{two();}, #{two(), 3})
end
do -- which variable a closure holds
  local a, b, fs = 1, 2, {}
  local function f() return a, b end local function g() return b, a end local function set(x) a = x end
  print(debug.upvalueid(f, 1) == debug.upvalueid(g, 2), debug.upvalueid(f, 1) == debug.upvalueid(f, 2), debug.upvalueid(f, 3), type(debug.upvalueid(f, 1)))
  for i = 1, 2 do local j = i fs[i] = function() return i + j, a end end
  print(debug.upvalueid(fs[1], 1) == debug.upvalueid(fs[2], 1), debug.upvalueid(fs[1], 3) == debug.upvalueid(fs[2], 3), debug.upvalueid(fs[1], 3) == debug.upvalueid(f, 1))
  debug.upvaluejoin(f, 2, g, 2) set(7) print(f()) print(g()) print((pcall(debug.upvaluejoin, f, 3, g, 1)), (pcall(debug.upvaluejoin, print, 1, g, 1)))
  print(pcall(pairs)) print(pcall(ipairs)) print((pairs(nil)) == next)
  print(load("local x <const> = 1\nx\n=\n2", "=c")) print(load("local t <const> = {} t[1] = 2 t.x = 3 return t.x + t[1]")())
end

-- Who is at fault, and where: an operation inside the library has no place, a complaint of the library has that of its caller.
do
  local function s(...) print((select(2, pcall(...)))) end
  s(function() table.sort({1, "a", 3}) end)
  s(function() ("a"):gsub("(", print) end)
  s(string.gsub, "a", "a", function() return {} end)
  s(function() string.gsub("a", "a", function() return {} end) end)
  s(function() table.sort({1, 2, 3, 4, 5, 6, 7, 8}, function() return true end) end)
  s(function() coroutine.wrap(function() error("x") end)() end)
end
-- `__newindex` comes into the metatable when that is already in use.
do
  local m, seen = {}, {}
  local t = setmetatable({}, m)
  t[1] = 1
  m.__newindex = function(_, k, v) seen[#seen + 1] = k end
  t[2], t.x = 2, 3
  print(#t, rawget(t, 2), rawget(t, "x"), seen[1], seen[2])
end

-- Alignment reads a field without consuming its value.
do
  local fmt = '< !8 > B Xs4 I2 !1 < i2 Xx = B > '
  local packed = "\1\0\0\0\18\52\254\255\7"
  for _=1,3 do
    assert(string.packsize(fmt) == #packed)
    assert(string.pack(fmt,1,0x1234,-2,7) == packed)
    local b,u,i,t,pos = string.unpack(fmt,packed)
    assert(b == 1 and u == 0x1234 and i == -2 and t == 7 and pos == #packed+1)
  end
  assert(string.packsize('x\0?') == 1)
  local function fails(why, f, ...)
    local ok, err = pcall(f,...)
    assert(not ok and err:find(why,1,true),err)
  end
  fails("invalid next option for option 'X'",string.packsize,"Xc2")
  fails("missing size for format option 'c'",string.packsize,"Xc")
  fails("invalid format option '?'",string.packsize,"X?")
  fails("alignment not power of 2",string.packsize,"!8Xi3")
  fails("integer overflow",string.pack,">i1",128)
  fails("data string too short",string.unpack,fmt,packed:sub(1,-2))
end

-- Raw IEEE NaNs from unpack must not collide with Quench value tags.
do
  local function bytes(...) return string.char(...) end
  local function nan(format, raw)
    local x = string.unpack(format, raw)
    assert(type(x) == "number" and math.type(x) == "float" and x ~= x)
  end
  nan(">f", bytes(0x7f,0xc0,0,1))
  nan(">f", bytes(0xff,0xc0,0,1))
  nan(">f", bytes(0xff,0xff,0xff,0xff))
  nan(">d", bytes(0x7f,0xf8,0,0,0,0,0,1))
  nan(">d", bytes(0xff,0xf8,0,0,0,0,0,1))
  nan(">d", bytes(0xff,0xf9,0,0,0,0,0,0))
  nan(">d", bytes(0xff,0xff,0,0,0,0,0,0))
  local exact = {
    {">f", bytes(0,0,0,0), bytes(0x80,0,0,0), bytes(0x7f,0x80,0,0), bytes(0xff,0x80,0,0)},
    {">d", bytes(0,0,0,0,0,0,0,0), bytes(0x80,0,0,0,0,0,0,0), bytes(0x7f,0xf0,0,0,0,0,0,0), bytes(0xff,0xf0,0,0,0,0,0,0)},
  }
  for _, c in ipairs(exact) do
    local format, pz, nz, pi, ni = table.unpack(c)
    local x = string.unpack(format, pz)
    assert(x == 0 and 1/x == math.huge and string.pack(format, x) == pz)
    x = string.unpack(format, nz)
    assert(x == 0 and 1/x == -math.huge and string.pack(format, x) == nz)
    assert(string.unpack(format, pi) == math.huge and string.pack(format, math.huge) == pi)
    assert(string.unpack(format, ni) == -math.huge and string.pack(format, -math.huge) == ni)
  end
end

-- Short integer lists, and the generic paths for observable comparisons.
do
  for n = 0, 17 do
    local a = {tag="array"}
    for i = 1, n do a[i] = (n-i) // 2 - 4 end
    table.sort(a)
    assert(a.tag == "array" and #a == n)
    for i = 1, n do assert(a[i] == (i-1) // 2 - 4) end
  end
  local a = {3, 0, -1, (1 << 47)-1, -(1 << 47)}
  table.sort(a)
  assert(a[1] == -(1 << 47) and a[5] == (1 << 47)-1)
  local b = {3, -1, math.maxinteger, 0.25, math.mininteger}
  table.sort(b)
  assert(b[1] == math.mininteger and b[3] == 0.25 and b[5] == math.maxinteger)
  local calls = 0
  table.sort(a, function(x,y) calls = calls + 1 return x > y end)
  assert(calls > 0 and a[1] == (1 << 47)-1)
  local backing = {4, 1, 3, 2, 99}
  local proxy = setmetatable({}, {__len=function() return 4 end,
                                  __index=backing, __newindex=backing})
  table.sort(proxy)
  assert(table.concat(backing, ",") == "1,2,3,4,99" and next(proxy) == nil)
  local sparse = setmetatable({4, 1, nil, 2}, {__len=function() return 4 end})
  assert(not pcall(table.sort, sparse))
  assert(not pcall(table.sort, "abc"))
end
-- Explicit GC steps must progress while automatic collection is stopped.
do
  local mode = collectgarbage("incremental")
  collectgarbage("stop")
  local function steps(kib)
    collectgarbage("collect")
    local t = {}
    for i=1,1000 do t[i] = {i} end
    local weak = setmetatable({t}, {__mode="v"})
    t = nil
    local n = 1
    while not collectgarbage("step", kib) do
      n = n + 1
      assert(n < 10000)
    end
    assert(weak[1] == nil)
    return n
  end
  local small = steps(1)
  assert(steps(16) < small)
  assert(not pcall(collectgarbage, "step", {}))
  assert(not collectgarbage("isrunning"))
  collectgarbage("restart")
  collectgarbage(mode)
  assert(collectgarbage("isrunning"))
end
-- A hot Lua wrapper can call a library function after heap growth released
-- the startup arena. Library functions have no Lua profiling slot.
do
  local function usage() return collectgarbage("count") end
  local data = string.rep("a", 1024*1024)
  collectgarbage()
  collectgarbage("stop")
  local x = usage()
  local t = {}
  for i=1,20000 do
    t[i] = {usage()}
  end
  assert(t[20000][1] > x and #data == 1024*1024)
  collectgarbage("restart")
end

do
  -- The plain-list unpack path copies its available prefix and returns nils
  -- for the rest, without hiding sparse or boxed hash keys.
  local t = {10, 20, 30}
  local r = table.pack(table.unpack(t, 2, 5))
  assert(r.n == 4 and r[1] == 20 and r[2] == 30 and r[3] == nil and r[4] == nil)
  local empty = table.pack(table.unpack({}, 1, 5))
  assert(empty.n == 5 and empty[1] == nil and empty[5] == nil)
  local b = 1 << 47
  local sparse = {[1] = 11, [3] = 33, [b] = 77}
  local q = table.pack(table.unpack(sparse, 1, 5))
  assert(q.n == 5 and q[1] == 11 and q[2] == nil and q[3] == 33 and q[4] == nil and q[5] == nil)
  local last = table.pack(table.unpack({[b] = 77}, b - 1, b))
  assert(last.n == 2 and last[1] == nil and last[2] == 77)
  local negative = {[-1] = 9, [1] = 12}
  local u = table.pack(table.unpack(negative, 1, 3))
  assert(u.n == 3 and u[1] == 12 and u[2] == nil and u[3] == nil)
end

do
  -- A suspended coroutine and its caller both retain a large list through a copy.
  local a = {}
  for i = 1, 262144 do a[i] = i end
  local resume = coroutine.wrap(function(b)
    coroutine.yield(b[131072])
    b[131072] = b[262144]
    return b
  end)
  assert(resume(a) == 131072)
  collectgarbage("collect")
  assert(resume() == a and a[131072] == 262144 and a[1] == 1)
end
