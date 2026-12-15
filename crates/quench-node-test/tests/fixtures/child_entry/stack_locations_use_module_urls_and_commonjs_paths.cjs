exports.capture = function capture() {
  const previous = Error.prepareStackTrace;
  Error.prepareStackTrace = (_, sites) => sites;
  const target = {};
  Error.captureStackTrace(target);
  const sites = target.stack;
  Error.prepareStackTrace = previous;
  return sites;
};
