let sample = Number(process.argv[2]);
const length = Number(process.argv[3]);
let energy = 0;
for (let i = 0; i < length; i++) {
    energy = energy + sample * sample;
    sample = sample + 3;
}
console.log(energy);
