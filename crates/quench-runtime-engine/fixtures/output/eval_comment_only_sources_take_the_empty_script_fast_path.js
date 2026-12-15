// forms: Specialized
if (eval('/* block comment */ // trailing comment') !== undefined) throw Error('comment completion');
if (eval('\uFEFF/* Unicode space */\u2028// line comment') !== undefined) throw Error('Unicode trivia');
if (eval('// line comment\u2028 11') !== 11) throw Error('line separator ended comment');
if (eval('/* comment */ 17') !== 17) throw Error('executable source was skipped');
let invalid = false;
try { eval('/* unterminated'); } catch (error) { invalid = error instanceof SyntaxError; }
if (!invalid) throw Error('unterminated comment accepted');
