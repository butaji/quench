// forms: Specialized
      let hooks=0;const key={toString(){hooks++;throw Error('key hook');}};
      for(const value of [null,undefined]) {
        for(const property of ['length',1,Symbol('x')]) {
          try { value[property]; throw Error('accepted nullish receiver'); }
          catch(error) { if(!(error instanceof TypeError)||error.message!==`Cannot read properties of ${value} (reading '${String(property)}')`)throw error; }
        }
        try { value[key]; throw Error('accepted object key'); }
        catch(error) { if(!(error instanceof TypeError)||error.message!==`Cannot read properties of ${value}`)throw error; }
      }
      if(hooks!==0)throw Error('rejected base invoked key conversion');
