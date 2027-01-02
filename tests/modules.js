import('./modules/a.mjs').then(m => print(Object.keys(m).join(), m.default(), m.r), e => print('failed', e.name, e.message));
