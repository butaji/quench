const values = [];
for (let i = 0; i < 300; i++) values[i] = i + 0.25;
values[17] = 3.0;
values[19] = -0.0;

function check(expected) {
    let hits = 0;
    for (let i = 0; i < 30000; i++) {
        if (values[17] === expected && 1 / values[19] < 0) hits++;
    }
    console.log(hits);
}

check(3);
values[17] = "3";
check("3");
delete values[17];
check(undefined);
