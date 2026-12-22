function f(){try{throw 1}finally{}}try{f();print("bad")}catch(e){print("ok")}
