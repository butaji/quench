const out=[];for(const target of [undefined,null,1,'x',true,1n,Symbol('x')]){
 try{Error.captureStackTrace(target);out.push('accepted')}catch(error){out.push([error.name,error.message,Reflect.ownKeys(error).filter(k=>k!=='stack')])}
}console.log(JSON.stringify(out));
