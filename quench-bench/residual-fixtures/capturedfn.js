function callVia(callback) {
    function invoke() {
        callback();
    }
    invoke();
}

function line() {
    console.log("called");
}

callVia(line);
