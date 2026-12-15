// timeout: 5
      let reads=0,coercions=0;
      const marker={get message(){reads++;throw 1},toString(){coercions++;throw 2}};
      try{throw marker}catch(error){console.log(error===marker,reads,coercions)}
      const error=new Error('handled');
      Object.defineProperty(error,'stack',{get(){reads++;throw 3}});
      error.toString=()=>{coercions++;throw 4};
      process.on('uncaughtException',value=>console.log(value===error,reads,coercions));
      process.nextTick(()=>{throw error});
    
