local N=50000 local t,h={},1 for i=1,N do t[i]=1 if i>10 then t[h]=nil h=h+1 end end collectgarbage() local kb=collectgarbage("count") print(kb<500 and "ok" or kb)
