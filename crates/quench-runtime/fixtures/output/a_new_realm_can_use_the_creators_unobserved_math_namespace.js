// forms: Unspecialized
var other = $262.createRealm().global; print(typeof other.Math); print(typeof other.Math.sin); print(other.Math.abs(-4));
// expect: object
// expect: function
// expect: 4
