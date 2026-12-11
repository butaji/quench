var extend = function (destination, source) {
  for (var property in source) {
    destination[property] = source[property];
  }
  return destination;
};
function Engine(options) {
  this.options = extend({ width: 100, pixel: 2 }, options || {});
  this.options.width /= this.options.pixel;
}
var size = "5,4".split(",");
var engine = new Engine({ width: process.argv.length > 2 ? 200 : 100, pixel: size[1] });
console.log(engine.options.width * 3 - size.length);
