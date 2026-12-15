
            print(/\u{3}/.exec('Auuu')[0]);
            print(/\u{41}/u.exec('Auuu')[0]);
            print(/\u{3}/.test('uuu'));
            print(/\u{3}/.test('A'));
            print(/\u{4A}/.exec('u{4A}')[0]);
            
// expect: uuu
// expect: A
// expect: true
// expect: false
// expect: u{4A}
