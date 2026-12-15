import { caught, viaParameter, nested, finalized, bad } from './library.mjs';
const events=[];
console.log(JSON.stringify([caught(),viaParameter(bad),nested(),finalized(events),events]));
