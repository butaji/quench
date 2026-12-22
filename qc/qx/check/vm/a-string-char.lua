local t={} for i=1,30000 do t[i]=65 end print(#string.char(table.unpack(t))==30000 and "ok" or "bad")
