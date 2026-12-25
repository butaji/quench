// An object with several hundred fields named in the program keeps its shape: reads, writes, order, deletes, accessors and lookups by computed name stay right.
function Wide(d) {
  this.f0 = d + 0; this.f1 = d + 1; this.f2 = d + 2; this.f3 = d + 3; this.f4 = d + 4; this.f5 = d + 5; this.f6 = d + 6; this.f7 = d + 7; this.f8 = d + 8; this.f9 = d + 9;
  this.f10 = d + 10; this.f11 = d + 11; this.f12 = d + 12; this.f13 = d + 13; this.f14 = d + 14; this.f15 = d + 15; this.f16 = d + 16; this.f17 = d + 17; this.f18 = d + 18; this.f19 = d + 19;
  this.f20 = d + 20; this.f21 = d + 21; this.f22 = d + 22; this.f23 = d + 23; this.f24 = d + 24; this.f25 = d + 25; this.f26 = d + 26; this.f27 = d + 27; this.f28 = d + 28; this.f29 = d + 29;
  this.f30 = d + 30; this.f31 = d + 31; this.f32 = d + 32; this.f33 = d + 33; this.f34 = d + 34; this.f35 = d + 35; this.f36 = d + 36; this.f37 = d + 37; this.f38 = d + 38; this.f39 = d + 39;
  this.f40 = d + 40; this.f41 = d + 41; this.f42 = d + 42; this.f43 = d + 43; this.f44 = d + 44; this.f45 = d + 45; this.f46 = d + 46; this.f47 = d + 47; this.f48 = d + 48; this.f49 = d + 49;
  this.f50 = d + 50; this.f51 = d + 51; this.f52 = d + 52; this.f53 = d + 53; this.f54 = d + 54; this.f55 = d + 55; this.f56 = d + 56; this.f57 = d + 57; this.f58 = d + 58; this.f59 = d + 59;
  this.f60 = d + 60; this.f61 = d + 61; this.f62 = d + 62; this.f63 = d + 63; this.f64 = d + 64; this.f65 = d + 65; this.f66 = d + 66; this.f67 = d + 67; this.f68 = d + 68; this.f69 = d + 69;
  this.f70 = d + 70; this.f71 = d + 71; this.f72 = d + 72; this.f73 = d + 73; this.f74 = d + 74; this.f75 = d + 75; this.f76 = d + 76; this.f77 = d + 77; this.f78 = d + 78; this.f79 = d + 79;
  this.f80 = d + 80; this.f81 = d + 81; this.f82 = d + 82; this.f83 = d + 83; this.f84 = d + 84; this.f85 = d + 85; this.f86 = d + 86; this.f87 = d + 87; this.f88 = d + 88; this.f89 = d + 89;
  this.f90 = d + 90; this.f91 = d + 91; this.f92 = d + 92; this.f93 = d + 93; this.f94 = d + 94; this.f95 = d + 95; this.f96 = d + 96; this.f97 = d + 97; this.f98 = d + 98; this.f99 = d + 99;
  this.f100 = d + 100; this.f101 = d + 101; this.f102 = d + 102; this.f103 = d + 103; this.f104 = d + 104; this.f105 = d + 105; this.f106 = d + 106; this.f107 = d + 107; this.f108 = d + 108; this.f109 = d + 109;
  this.f110 = d + 110; this.f111 = d + 111; this.f112 = d + 112; this.f113 = d + 113; this.f114 = d + 114; this.f115 = d + 115; this.f116 = d + 116; this.f117 = d + 117; this.f118 = d + 118; this.f119 = d + 119;
  this.f120 = d + 120; this.f121 = d + 121; this.f122 = d + 122; this.f123 = d + 123; this.f124 = d + 124; this.f125 = d + 125; this.f126 = d + 126; this.f127 = d + 127; this.f128 = d + 128; this.f129 = d + 129;
  this.f130 = d + 130; this.f131 = d + 131; this.f132 = d + 132; this.f133 = d + 133; this.f134 = d + 134; this.f135 = d + 135; this.f136 = d + 136; this.f137 = d + 137; this.f138 = d + 138; this.f139 = d + 139;
  this.f140 = d + 140; this.f141 = d + 141; this.f142 = d + 142; this.f143 = d + 143; this.f144 = d + 144; this.f145 = d + 145; this.f146 = d + 146; this.f147 = d + 147; this.f148 = d + 148; this.f149 = d + 149;
  this.f150 = d + 150; this.f151 = d + 151; this.f152 = d + 152; this.f153 = d + 153; this.f154 = d + 154; this.f155 = d + 155; this.f156 = d + 156; this.f157 = d + 157; this.f158 = d + 158; this.f159 = d + 159;
  this.f160 = d + 160; this.f161 = d + 161; this.f162 = d + 162; this.f163 = d + 163; this.f164 = d + 164; this.f165 = d + 165; this.f166 = d + 166; this.f167 = d + 167; this.f168 = d + 168; this.f169 = d + 169;
  this.f170 = d + 170; this.f171 = d + 171; this.f172 = d + 172; this.f173 = d + 173; this.f174 = d + 174; this.f175 = d + 175; this.f176 = d + 176; this.f177 = d + 177; this.f178 = d + 178; this.f179 = d + 179;
  this.f180 = d + 180; this.f181 = d + 181; this.f182 = d + 182; this.f183 = d + 183; this.f184 = d + 184; this.f185 = d + 185; this.f186 = d + 186; this.f187 = d + 187; this.f188 = d + 188; this.f189 = d + 189;
  this.f190 = d + 190; this.f191 = d + 191; this.f192 = d + 192; this.f193 = d + 193; this.f194 = d + 194; this.f195 = d + 195; this.f196 = d + 196; this.f197 = d + 197; this.f198 = d + 198; this.f199 = d + 199;
  this.f200 = d + 200; this.f201 = d + 201; this.f202 = d + 202; this.f203 = d + 203; this.f204 = d + 204; this.f205 = d + 205; this.f206 = d + 206; this.f207 = d + 207; this.f208 = d + 208; this.f209 = d + 209;
  this.f210 = d + 210; this.f211 = d + 211; this.f212 = d + 212; this.f213 = d + 213; this.f214 = d + 214; this.f215 = d + 215; this.f216 = d + 216; this.f217 = d + 217; this.f218 = d + 218; this.f219 = d + 219;
  this.f220 = d + 220; this.f221 = d + 221; this.f222 = d + 222; this.f223 = d + 223; this.f224 = d + 224; this.f225 = d + 225; this.f226 = d + 226; this.f227 = d + 227; this.f228 = d + 228; this.f229 = d + 229;
  this.f230 = d + 230; this.f231 = d + 231; this.f232 = d + 232; this.f233 = d + 233; this.f234 = d + 234; this.f235 = d + 235; this.f236 = d + 236; this.f237 = d + 237; this.f238 = d + 238; this.f239 = d + 239;
  this.f240 = d + 240; this.f241 = d + 241; this.f242 = d + 242; this.f243 = d + 243; this.f244 = d + 244; this.f245 = d + 245; this.f246 = d + 246; this.f247 = d + 247; this.f248 = d + 248; this.f249 = d + 249;
  this.f250 = d + 250; this.f251 = d + 251; this.f252 = d + 252; this.f253 = d + 253; this.f254 = d + 254; this.f255 = d + 255; this.f256 = d + 256; this.f257 = d + 257; this.f258 = d + 258; this.f259 = d + 259;
  this.f260 = d + 260; this.f261 = d + 261; this.f262 = d + 262; this.f263 = d + 263; this.f264 = d + 264; this.f265 = d + 265; this.f266 = d + 266; this.f267 = d + 267; this.f268 = d + 268; this.f269 = d + 269;
  this.f270 = d + 270; this.f271 = d + 271; this.f272 = d + 272; this.f273 = d + 273; this.f274 = d + 274; this.f275 = d + 275; this.f276 = d + 276; this.f277 = d + 277; this.f278 = d + 278; this.f279 = d + 279;
  this.f280 = d + 280; this.f281 = d + 281; this.f282 = d + 282; this.f283 = d + 283; this.f284 = d + 284; this.f285 = d + 285; this.f286 = d + 286; this.f287 = d + 287; this.f288 = d + 288; this.f289 = d + 289;
  this.f290 = d + 290; this.f291 = d + 291; this.f292 = d + 292; this.f293 = d + 293; this.f294 = d + 294; this.f295 = d + 295; this.f296 = d + 296; this.f297 = d + 297; this.f298 = d + 298; this.f299 = d + 299;
}
const lit = {
  g0: 0, g1: 3, g2: 6, g3: 9, g4: 12, g5: 15, g6: 18, g7: 21, g8: 24, g9: 27,
  g10: 30, g11: 33, g12: 36, g13: 39, g14: 42, g15: 45, g16: 48, g17: 51, g18: 54, g19: 57,
  g20: 60, g21: 63, g22: 66, g23: 69, g24: 72, g25: 75, g26: 78, g27: 81, g28: 84, g29: 87,
  g30: 90, g31: 93, g32: 96, g33: 99, g34: 102, g35: 105, g36: 108, g37: 111, g38: 114, g39: 117,
  g40: 120, g41: 123, g42: 126, g43: 129, g44: 132, g45: 135, g46: 138, g47: 141, g48: 144, g49: 147,
  g50: 150, g51: 153, g52: 156, g53: 159, g54: 162, g55: 165, g56: 168, g57: 171, g58: 174, g59: 177,
  g60: 180, g61: 183, g62: 186, g63: 189, g64: 192, g65: 195, g66: 198, g67: 201, g68: 204, g69: 207,
  g70: 210, g71: 213, g72: 216, g73: 219, g74: 222, g75: 225, g76: 228, g77: 231, g78: 234, g79: 237,
  g80: 240, g81: 243, g82: 246, g83: 249, g84: 252, g85: 255, g86: 258, g87: 261, g88: 264, g89: 267,
  g90: 270, g91: 273, g92: 276, g93: 279, g94: 282, g95: 285, g96: 288, g97: 291, g98: 294, g99: 297,
  g100: 300, g101: 303, g102: 306, g103: 309, g104: 312, g105: 315, g106: 318, g107: 321, g108: 324, g109: 327,
  g110: 330, g111: 333, g112: 336, g113: 339, g114: 342, g115: 345, g116: 348, g117: 351, g118: 354, g119: 357,
  g120: 360, g121: 363, g122: 366, g123: 369, g124: 372, g125: 375, g126: 378, g127: 381, g128: 384, g129: 387,
  g130: 390, g131: 393, g132: 396, g133: 399, g134: 402, g135: 405, g136: 408, g137: 411, g138: 414, g139: 417,
  g140: 420, g141: 423, g142: 426, g143: 429, g144: 432, g145: 435, g146: 438, g147: 441, g148: 444, g149: 447,
  g150: 450, g151: 453, g152: 456, g153: 459, g154: 462, g155: 465, g156: 468, g157: 471, g158: 474, g159: 477,
  g160: 480, g161: 483, g162: 486, g163: 489, g164: 492, g165: 495, g166: 498, g167: 501, g168: 504, g169: 507,
  g170: 510, g171: 513, g172: 516, g173: 519, g174: 522, g175: 525, g176: 528, g177: 531, g178: 534, g179: 537,
  g180: 540, g181: 543, g182: 546, g183: 549, g184: 552, g185: 555, g186: 558, g187: 561, g188: 564, g189: 567,
  g190: 570, g191: 573, g192: 576, g193: 579, g194: 582, g195: 585, g196: 588, g197: 591, g198: 594, g199: 597,
};
function eq(a, b, what) { if (a !== b) throw new Error(what + ': ' + a + ' is not ' + b); }
const a = new Wide(0), b = new Wide(1000);
eq(Object.keys(a).length, 300, 'keys');
eq(Object.keys(a).join(), Array.from({ length: 300 }, (_, i) => 'f' + i).join(), 'order');
let s = 0;
for (let r = 0; r < 20; r++) for (let i = 0; i < 300; i++) s += b['f' + i] - a['f' + i];
eq(s, 6000000, 'computed reads');
for (const i of [0, 63, 64, 65, 95, 96, 127, 128, 129, 299]) {
  eq(a['f' + i], i, 'f' + i);
  a['f' + i] = -i; eq(a['f' + i], -i, 'written f' + i);
  eq('x' + i in a, false, 'absent'); eq(a['x' + i], undefined, 'absent read');
  eq(b['f' + i], 1000 + i, 'the other object');
}
let x = 250, k = -a.f0 + 7;
a.f7 = k;
for (let r = 0; r < 2000; r++) { a.f250 = a.f250 + a.f7; a.f7 = (a.f7 + 1) & 15; x += k; k = (k + 1) & 15; }
eq(a.f250, x, 'named loop');
eq(lit.g199, 597, 'literal'); eq(lit['g' + 100], 300, 'literal computed'); eq(Object.keys(lit).length, 200, 'literal keys');
delete b.f100; eq('f100' in b, false, 'deleted'); eq(b.f101, 1101, 'after delete'); eq(Object.keys(b).length, 299, 'keys after delete');
b.f100 = 5; eq(Object.keys(b)[299], 'f100', 'added again, last');
const c = new Wide(0);
Object.defineProperty(c, 'f200', { get() { return 'got'; }, enumerable: false, configurable: true });
eq(c.f200, 'got', 'accessor'); eq(c['f' + 200], 'got', 'accessor computed'); eq(Object.keys(c).length, 299, 'hidden'); eq(c.f201, 201, 'after accessor');
Object.freeze(c); try { c.f3 = 9; } catch (e) {} eq(c.f3, 3, 'frozen');
const d = Object.create(new Wide(7)); eq(d.f280, 287, 'inherited'); eq(d['f' + 281], 288, 'inherited computed'); d.f280 = 1; eq(d.f280, 1, 'own'); eq(Object.getPrototypeOf(d).f280, 287, 'the prototype keeps its own');
eq(JSON.stringify(Object.assign({}, new Wide(0))), JSON.stringify(new Wide(0)), 'copied');
console.log('js wide objects ok');
