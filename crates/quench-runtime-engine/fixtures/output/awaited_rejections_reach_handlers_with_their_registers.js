// forms: Specialized
// A register read only by the catch handler stays live across an `await` that resumes by
// throwing into it.
async function f() { var err = {}; try { await Promise.reject(err); } catch (e) { print(e === err); } } f();
// expect: true
