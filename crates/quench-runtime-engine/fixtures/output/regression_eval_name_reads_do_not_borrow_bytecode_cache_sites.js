
            print(eval('(42)'));
            print(eval('({answer: 42})').answer);
            var expression = eval('(/a/)');
            print(expression.source);
            print(expression.test('a'));
            var visible = 7;
            print(eval('visible'));
            
// expect: 42
// expect: 42
// expect: a
// expect: true
// expect: 7
