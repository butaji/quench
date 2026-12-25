local N=80 local k={} for r=1,N do for i=1,20000 do local t={i,i,i,i,i,i,i,i} if i%64==0 then k[i//64]=t end end end print("ok")
