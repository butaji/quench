// forms: Specialized
      for(const name of ['includes','indexOf','join','reverse','fill','copyWithin','slice','keys','values','entries']) {
        for(const detached of [false,true]) {
          const buffer=new ArrayBuffer(8,{maxByteLength:16}),view=new Uint8Array(buffer,4,2);
          if(detached)buffer.transfer();else buffer.resize(2);
          let called=false;
          const argument={valueOf(){called=true;throw Error('argument coercion');},toString(){called=true;throw Error('argument coercion');}};
          try{Uint8Array.prototype[name].call(view,argument);throw Error('accepted invalid backing');}
          catch(error){
            const state=name==='keys'?'detached':'detached or out-of-bounds';
            if(!(error instanceof TypeError)||error.message!==`Cannot perform %TypedArray%.prototype.${name} on a ${state} ArrayBuffer`)throw error;
          }
          if(called)throw Error('converted argument before validating receiver');
        }
        const value={toString(){throw Error('public conversion');}};
        try{Uint8Array.prototype[name].call(value);throw Error('accepted invalid brand');}
        catch(error){
          const expected=name==='join'||name==='slice'?`Method %TypedArray%.prototype.${name} called on incompatible receiver [object Object]`:'this is not a typed array.';
          if(!(error instanceof TypeError)||error.message!==expected)throw error;
        }
      }
