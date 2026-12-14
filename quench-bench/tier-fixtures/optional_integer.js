function check(present) {
    var item = {};
    if (present) item.next = 0;
    if (item.next === undefined) console.log("absent");
    else console.log("present");
}
check(false);
check(true);
