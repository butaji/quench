//! OSR call-inlining test programs: the guest sources the tests in the parent run.

/// The `source` text of `shared_osr_inlines_plain_captured_callee_with_identity_guard`.
pub(super) const SHARED_OSR_INLINES_PLAIN_CAPTURED_CALLEE_WITH_IDENTITY_GUARD_SOURCE: &str = r#"
          (function scope() {
            let identity = function identity(x) { 'use strict'; return x; };
            function callShape(n, value) {
              let sum = 0;
              for (let i = 0; i < n; i++) sum += identity(value);
              return sum;
            }
            let sum = 0;
            for (let warm = 0; warm < 40; warm++) sum += callShape(2000, 2);
            print(sum);
            print(callShape(10, 2147483647));
            let coercions = 0;
            print(callShape(10, { valueOf() { coercions++; $262.gc(); return 3; } }));
            print(coercions);
            identity = function replacement(x) { 'use strict'; return x + 7; };
            $262.gc();
            print(callShape(20, 2));
            let effects = 0;
            const marker = {};
            const value = { valueOf() {
              effects++; $262.gc();
              identity = function after(x) { 'use strict'; return 11; };
              print(callShape(3, 2));
              if (effects === 1) throw marker;
              return 3;
            } };
            try { callShape(20, value); } catch (error) { print(error === marker); }
            print(effects);
            print(callShape(20, 2));
          })();
        "#;

/// The program source of `shared_osr_inlines_method_calls_in_a_loop`.
pub(super) const SHARED_OSR_INLINES_METHOD_CALLS_IN_A_LOOP_SOURCE: &str = r#"
function am3(i,x,w,j,c,n) {
  var this_array = this.array;
  var w_array    = w.array;
  var xl = x&0x3fff, xh = x>>14;
  while(--n >= 0) {
    var l = this_array[i]&0x3fff;
    var h = this_array[i++]>>14;
    var m = xh*l+h*xl;
    l = xl*l+((m&0x3fff)<<14)+w_array[j]+c;
    c = (l>>28)+(m>>14)+xh*h;
    w_array[j++] = l&0xfffffff;
  }
  return c;
}
function B(n) { this.array = []; this.t = n; for (var k = 0; k < n; k++) this.array.push((k * 2654435761) & 0xfffffff); }
B.prototype.am = am3;
function sq(x, r) {
  var x_array = x.array, r_array = r.array, s = 0;
  for (var i = 0; i < x.t - 1; ++i) {
    var c = x.am(i, x_array[i], r, 2 * i, 0, 1);
    s = (s + c + x.am(i + 1, 2 * x_array[i], r, 2 * i + 1, c, x.t - i - 1)) | 0;
  }
  return s;
}
var a = new B(40), w = new B(100), t = 0;
for (var q = 0; q < 3000; q++) t = (t + sq(a, w)) | 0;
print(t + " " + w.array[5] + " " + w.array[77]);

    "#;

/// The program source of `shared_osr_inlined_callee_leaves_through_its_activation`.
pub(super) const SHARED_OSR_INLINED_CALLEE_LEAVES_THROUGH_ITS_ACTIVATION_SOURCE: &str = r#"
function addRun(src, w, j, n, c) {
  var w_array = w.arr, s_array = src.arr;
  var s = c;
  while (--n >= 0) {
    s = s + s_array[j];
    w_array[j++] = s & 1023;
  }
  return s;
}
function Box(n) { this.arr = []; for (var k = 0; k < n; k++) this.arr.push(k % 13); }
Box.prototype.run = addRun;
function drive(x, src, w, rounds) {
  var t = 0;
  for (var i = 0; i < rounds; i++) {
    var c = x.run(src, w, i & 31, 20, i);
    t = (t + (c | 0)) | 0;
  }
  return t;
}
var x = new Box(10), src = new Box(100), w = new Box(100), total = 0;
for (var q = 0; q < 300; q++) total = (total + drive(x, src, w, 200)) | 0;
src.arr[40] = 3.25;     // doubles from here on: widening inside the callee
for (var q = 0; q < 20; q++) total = (total + drive(x, src, w, 200)) | 0;
src.arr[44] = "9";      // a string: every pass reaching it leaves mid-callee
for (var q = 0; q < 20; q++) total = (total + drive(x, src, w, 200)) | 0;
print(total + " " + w.arr.slice(35, 50).join(","));

    "#;

/// The program source of `shared_osr_inlines_calls_on_a_receiver_a_field_read_gives`.
pub(super) const SHARED_OSR_INLINES_CALLS_ON_A_RECEIVER_A_FIELD_READ_GIVES_SOURCE: &str = r#"(function () {
var DM = 0xfffffff, DV = 0x10000000;
function am3(i,x,w,j,c,n) {
  var this_array = this.array;
  var w_array    = w.array;
  var xl = x&0x3fff, xh = x>>14;
  while(--n >= 0) {
    var l = this_array[i]&0x3fff;
    var h = this_array[i++]>>14;
    var m = xh*l+h*xl;
    l = xl*l+((m&0x3fff)<<14)+w_array[j]+c;
    c = (l>>28)+(m>>14)+xh*h;
    w_array[j++] = l&0xfffffff;
  }
  return c;
}
function B(n, seed) { this.array = []; this.t = n; for (var k = 0; k < n; k++) this.array.push(((k + seed) * 2654435761) & 0xfffffff); }
B.prototype.am = am3;
function M(m) { this.m = m; this.mpl = 0x1234; this.mph = 0x56; this.um = 0x7fff; }
M.prototype.reduce = function reduce(x) {
  var x_array = x.array;
  for (var i = 0; i < this.m.t; ++i) {
    var j = x_array[i]&0x7fff;
    var u0 = (j*this.mpl+(((j*this.mph+(x_array[i]>>15)*this.mpl)&this.um)<<15))&DM;
    j = i+this.m.t;
    x_array[j] += this.m.am(0,u0,x,i,0,this.m.t);
    while(x_array[j] >= DV) { x_array[j] -= DV; x_array[++j]++; }
  }
  var s = 0;
  for (var k = 0; k < x_array.length; k++) s = (s * 31 + x_array[k]) | 0;
  return s;
};
var mod = new M(new B(30, 7)), t = 0;
for (var q = 0; q < 2000; q++) { var x = new B(61, q); x.array.push(0); t = (t + mod.reduce(x)) | 0; }
print(t);
})();
"#;
