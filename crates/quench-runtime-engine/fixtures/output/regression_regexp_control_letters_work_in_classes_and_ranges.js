
            print(/[\cA]/u.test('\u0001'));
            print(/[\cz]/u.exec('\u001A')[0].charCodeAt(0));
            print(/[\cA-\cZ]/u.test('\u0007'));
            print(/[\cA-\cZ]/u.test('A'));
            print(/[\cA]/v.test('\u0001'));
            print(/[\cA]/.test('\u0001'));
            print(/[\\cA]/u.test('c'));
            
// expect: true
// expect: 26
// expect: true
// expect: false
// expect: true
// expect: true
// expect: true
