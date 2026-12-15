
            var rows = [
                ['\n', '\\n'], ['\\\n', '\\n'], ['\\\\\n', '\\\\\\n'],
                ['\r', '\\r'], ['\\\r', '\\r'],
                ['\u2028', '\\u2028'], ['\\\u2028', '\\u2028'],
                ['\u2029', '\\u2029'], ['\\\u2029', '\\u2029'],
                ['/', '\\/'], ['[/]', '[/]'], ['[\\/]', '[\\/]'],
                ['\\[/\\]', '\\[\\/\\]']
            ];
            var passed = 0;
            for (var row of rows) {
                var expression = new RegExp(row[0]);
                if (expression.source === row[1]) passed++;
                if (eval('/' + expression.source + '/').source === row[1]) passed++;
                if (expression.toString() === '/' + row[1] + '/') passed++;
            }
            print(passed);
            
// expect: 39
