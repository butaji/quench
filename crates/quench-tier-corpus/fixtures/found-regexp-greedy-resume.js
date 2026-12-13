var re = /^(180(\.0+)?|\d{1,2}(\.\d+)?)$/;
     for (var k = 0; k < 4100; k++) { re.test('184'); }
     var out = [];
     ['180.00001', '180.1', '180.0', '18.1', '184', ' -180.0', ' -180.00001'].forEach(function (s) {
       var found = re.exec(s);
       out.push(found ? found[0] + '|' + found[1] + '|' + found[2] + '|' + found[3] : 'null');
     });
     throw out.join(';');