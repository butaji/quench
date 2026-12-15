var visible=3;var alias=globalThis;alias.visible++;print(visible);globalThis.visible--;print(visible);
    let shadow=7;Object.defineProperty(globalThis,'shadow',{value:2,writable:true,configurable:true});print(globalThis.shadow++);print(shadow);print(globalThis.shadow);
    globalThis.shadow=6;print(shadow);print(globalThis.shadow);
    const fixed=9;Object.defineProperty(globalThis,'fixed',{value:4,writable:true,configurable:true});print(globalThis.fixed++);print(fixed);print(globalThis.fixed);
    function local(){let globalThis={field:1};let field=8;print(globalThis.field++);print(globalThis.field);print(field);}local();
    
// expect: 4
// expect: 3
// expect: 2
// expect: 7
// expect: 3
// expect: 7
// expect: 6
// expect: 4
// expect: 9
// expect: 5
// expect: 1
// expect: 2
// expect: 8
