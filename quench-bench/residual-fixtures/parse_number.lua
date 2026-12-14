local parse = tonumber
if parse("bad") then
    print("invalid input accepted")
elseif parse("0x2a") ~= 42.0 or parse(" 42.0 ") ~= 42 then
    print("wrong numeric value")
elseif parse("1.25") == 1 or parse("0") ~= 0 then
    print("wrong comparison")
elseif parse("0") then
    print("zero is present")
else
    print("zero is missing")
end
