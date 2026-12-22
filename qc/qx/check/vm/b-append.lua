local s="" for i=1,200000 do s=s.."abcdefgh" end print(#s==1600000 and "ok" or "bad")
