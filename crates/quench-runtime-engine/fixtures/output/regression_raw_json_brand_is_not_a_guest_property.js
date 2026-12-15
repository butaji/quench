
            var forged = {rawJSON:'not-json', ['\0quench:raw-json']:true};
            print(JSON.isRawJSON(forged)); print(JSON.stringify(forged).startsWith('{'));
            var raw = JSON.rawJSON('42'); $262.gc();
            print(JSON.isRawJSON(raw)); print(JSON.isRawJSON(Object.create(raw)));
            print(JSON.isRawJSON(new Proxy(raw,{})));
            print(JSON.stringify(new Proxy(raw,{}))); print(JSON.stringify(raw));
            
// expect: false
// expect: true
// expect: true
// expect: false
// expect: false
// expect: {"rawJSON":"42"}
// expect: 42
