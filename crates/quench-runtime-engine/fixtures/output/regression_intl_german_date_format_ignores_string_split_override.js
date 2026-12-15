
            var possibleAnswers = ["1.1.1970", "2.1.1970", "3.1.1970"];
            var replacements = ["", "x-foo", "de-u-co", "en-US"];
            for (var index = 0; index < replacements.length; index++) {
                String.prototype[Symbol.split] = function() { return [replacements[index]]; };
                var formatted = Intl.DateTimeFormat("de", { timeZone: "UTC" }).format(86400000);
                print(formatted);
                print(possibleAnswers.includes(formatted));
            }
            
// expect: 2.1.1970
// expect: true
// expect: 2.1.1970
// expect: true
// expect: 2.1.1970
// expect: true
// expect: 2.1.1970
// expect: true
