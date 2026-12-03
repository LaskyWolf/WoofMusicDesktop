// Shared by every page here: sample songs, drawn covers, icons, and the pup and stickers.
const svg = (box, inner, extra = '') => `<svg viewBox="${box}" ${extra}>${inner}</svg>`;
const rect = (x, y, w, h, fill, rx = 0, more = '') => `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${fill}" rx="${rx}" ${more}/>`;
const dot = (x, y, r, fill) => `<circle cx="${x}" cy="${y}" r="${r}" fill="${fill}"/>`;
const path = (d, fill, more = '') => `<path d="${d}" fill="${fill}" ${more}/>`;
const stroke = (d, color, width) => `<path d="${d}" fill="none" stroke="${color}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round"/>`;

// Square covers. The songs, artists and playlists are made up.
const star5 = (x, y, r, fill) => path([...Array(10)].map((_, i) => {
  const a = Math.PI * (i / 5 - .5), q = i % 2 ? r * .45 : r;
  return `${i ? 'L' : 'M'}${(x + q * Math.cos(a)).toFixed(1)} ${(y + q * Math.sin(a)).toFixed(1)}`;
}).join('') + 'Z', fill);
const ground = fill => rect(0, 0, 100, 100, fill);
const COVERS = [
  ['#20407a', ground('#20407a') + dot(74, 26, 13, '#f6e7b4') + rect(0, 66, 100, 34, '#14305f') + path('M18 60H82L72 74H28Z', '#f2efe6') + rect(36, 46, 28, 14, '#e0653a') + rect(44, 34, 8, 12, '#f2efe6') + stroke('M10 82H40M54 88H92M22 94H50', '#6f9be0', 2.5)],
  ['#b8431f', ground('#f08a3c') + [0, 1, 2, 3].map(i => rect(0, 58 + i * 11, 100, 6, ['#d9582a', '#b8431f', '#8c2f1c', '#5f1f1a'][i])).join('') + dot(50, 44, 24, '#ffe0a0')],
  ['#1d6b61', ground('#1d6b61') + [[22, 24], [52, 24], [82, 24], [22, 54], [52, 54], [82, 54], [22, 84], [52, 84], [82, 84]].map(([x, y], i) => path(`M${x - 12} ${y}A12 12 0 0 1 ${x + 12} ${y}Z`, ['#ffd45e', '#f4f1e4', '#ff8e6b'][(i * 2 + (i / 3 | 0)) % 3]) + stroke(`M${x} ${y}V${y + 8}`, '#0d3a35', 2)).join('')],
  ['#8a4b2c', ground('#f5dfbe') + path('M62 10L86 42 58 66 36 34Z', '#b5622f') + path('M62 10L58 66 36 34Z', '#8a4b2c') + stroke('M58 66Q46 78 54 84T40 98', '#8a4b2c', 2.5)],
  ['#a5313f', ground('#e7b9a8') + rect(14, 32, 72, 48, '#a5313f', 8) + dot(36, 56, 15, '#f7e7d6') + dot(36, 56, 6, '#a5313f') + rect(58, 42, 20, 9, '#f7e7d6', 2) + dot(62, 64, 4, '#f7e7d6') + dot(74, 64, 4, '#f7e7d6') + stroke('M30 32L60 12', '#5d1820', 3)],
  ['#8d7a0f', ground('#f6ecae') + dot(50, 50, 36, '#f2c81b') + dot(50, 50, 30, '#fff6c9') + [...Array(8)].map((_, i) => `<path d="M50 50L43 25Q50 20 57 25Z" fill="#f7d94c" transform="rotate(${i * 45} 50 50)"/>`).join('')],
  ['#312a6b', ground('#1a1745') + rect(12, 30, 76, 44, '#e8556d', 8) + [18, 36, 54].map(x => rect(x, 38, 14, 14, '#ffe9a8', 3)).join('') + rect(72, 38, 12, 28, '#ffe9a8', 3) + dot(30, 76, 8, '#0c0a26') + dot(68, 76, 8, '#0c0a26') + dot(20, 14, 1.6, '#fff') + dot(52, 18, 1.6, '#fff') + dot(84, 12, 1.6, '#fff')],
  ['#2e6a34', ground('#12261a') + dot(50, 108, 64, '#2e6a34') + dot(50, 108, 48, '#4f9a3f') + dot(50, 108, 32, '#8ecb4d') + stroke('M14 34H60M34 22H86M26 46H74', '#ff5fa2', 4)],
  ['#3a6f93', ground('#dfeaf0') + rect(18, 12, 64, 76, '#3a6f93', 4) + rect(24, 18, 24, 30, '#a9d3e6') + rect(52, 18, 24, 30, '#a9d3e6') + rect(24, 52, 24, 30, '#78b1cd') + rect(52, 52, 24, 30, '#78b1cd') + stroke('M24 70Q32 62 40 70T56 70 76 68', '#fff', 3)],
  ['#5a2f7a', ground('#5a2f7a') + rect(34, 0, 32, 100, '#3c1c56') + [[50, 20, 9], [50, 50, 12], [50, 84, 8], [16, 34, 5], [84, 66, 6]].map(([x, y, r]) => star5(x, y, r, '#ffd9f0')).join('')],
  ['#256d8a', ground('#f2f0e6') + `<g fill="none" stroke="#256d8a" stroke-width="5"><circle cx="28" cy="64" r="17"/><circle cx="72" cy="64" r="17"/></g>` + stroke('M28 64L42 38H66L72 64M42 38L52 64 66 38M28 64H52M38 32H46M66 38L64 28H72', '#e0653a', 4)],
  ['#9b3f74', ground('#f3c4d6') + path('M0 100V62L26 34 50 60 70 42 100 70V100Z', '#9b3f74') + path('M0 100V80L30 62 60 84 100 60V100Z', '#5c2350') + dot(76, 24, 10, '#fff3c4')],
];
const tint = i => COVERS[i % COVERS.length][0];
const art = (i, size, radius = 8, style = '') => `<i class="cv" style="${size ? `width:${size}px;height:${size}px;` : ''}border-radius:${radius}px;${style}">${svg('0 0 100 100', COVERS[i % COVERS.length][1], 'preserveAspectRatio="xMidYMid slice" aria-hidden="true"')}</i>`;

const SONGS = [
  ['Slow Ferry Home', 'Tin Kettle Club', '3:42', 1], ['Postcard Weather', 'Velda Mossgrove', '4:05', 1], ['Nine Umbrellas', 'The Borrowed Ladders', '2:58', 1],
  ['Copper Kite', 'Ines Quillon', '3:17', 0], ['Kitchen Radio', 'Pollen & Toast', '3:31', 1], ['Half a Lemon', 'Orrin Dapplewood', '2:44', 1],
  ['Last Bus, Front Seat', 'Tin Kettle Club', '4:26', 0], ['Moss and Neon', 'Lantern Dentists', '3:09', 1], ['Salt on the Window', 'Velda Mossgrove', '5:12', 1],
  ['Elevator Stars', 'Ines Quillon', '3:55', 1], ['Two Wheels, No Map', 'The Borrowed Ladders', '3:20', 0], ['Pink Foothills', 'Pollen & Toast', '4:48', 1],
].map(([title, artist, dur, dl], i) => ({ i, title, artist, dur, dl }));
const LISTS = [['Rainy Desk', 48, 8], ['Sunday Pancakes', 36, 5], ['Long Way Round', 112, 10], ['Late Kitchen', 64, 4], ['Window Seat', 27, 0], ['Tiny Parade', 19, 2], ['Soft Landing', 41, 11], ['Night Errands', 53, 6]]
  .map(([title, count, i]) => ({ title, count, i }));

// Drawn to read like the SF Symbols the app uses.
const ring = (x, y, r, width) => `<circle cx="${x}" cy="${y}" r="${r}" fill="none" stroke="currentColor" stroke-width="${width}"/>`;
const ink = (d, width = 2.2) => stroke(d, 'currentColor', width);
const solid = d => path(d, 'currentColor');
const HEART = 'M12 20.500S3 15 3 8.900C3 5.900 5.200 4 7.600 4 9.500 4 11.100 5 12 6.700 12.900 5 14.500 4 16.400 4 18.800 4 21 5.900 21 8.900 21 15 12 20.500 12 20.500Z';
const BUBBLE = 'M5.500 4.500h13a2.500 2.500 0 0 1 2.500 2.500v8a2.500 2.500 0 0 1-2.500 2.500H12L7.500 21v-3.500h-2A2.500 2.500 0 0 1 3 15V7a2.500 2.500 0 0 1 2.500-2.500Z';
const G = {
  home: solid('M12 3 2.500 11h2.600v9.500h5v-6h3.800v6h5V11h2.600Z'),
  library: rect(3, 8.500, 18, 13, 'currentColor', 3) + ink('M6 5.500h12M8 2.600h8', 1.800) + stroke('M10.500 17.500V12l4-1v5.500', 'var(--knock,#fff)', 1.500) + dot(9.500, 17.700, 1.400, 'var(--knock,#fff)') + dot(13.500, 16.700, 1.400, 'var(--knock,#fff)'),
  explore: solid('M13 2c.4 4-5 6.500-6.600 10.400C4.700 17 7.800 22 12.100 22c4.500 0 7.400-3.500 6.900-7.900-.3-2.600-1.900-4.300-2.800-6.300-.5 1.300-1 2-1.900 2.600C14.800 7.400 14.700 4.400 13 2Z'),
  search: ring(10.500, 10.500, 6.500, 2.400) + ink('M15.500 15.500L21 21', 2.600),
  bell: solid('M12 2.500a6 6 0 0 0-6 6c0 5-2 6.500-2 8h16c0-1.500-2-3-2-8a6 6 0 0 0-6-6ZM9.500 18.500a2.500 2.500 0 0 0 5 0Z'),
  belline: ink('M12 3.500a5.300 5.300 0 0 0-5.300 5.300c0 4.600-1.900 5.900-1.900 7.400h14.400c0-1.500-1.900-2.800-1.900-7.400A5.300 5.300 0 0 0 12 3.500ZM10 19.700q2 1.800 4 0', 1.900),
  recent: ink('M4.500 8.500A8.600 8.600 0 1 1 3.500 13M4 4v4.800h4.800M12 7.500V12.500l3.300 2', 2),
  plus: ink('M12 4.500v15M4.500 12h15', 2.300),
  more: dot(5, 12, 2, 'currentColor') + dot(12, 12, 2, 'currentColor') + dot(19, 12, 2, 'currentColor'),
  play: solid('M7 4.200v15.600c0 .9 1 1.400 1.700.9l11.500-7.800a1.100 1.100 0 0 0 0-1.800L8.700 3.300C8 2.800 7 3.300 7 4.200Z'),
  pause: rect(5.500, 3.500, 4.800, 17, 'currentColor', 1.500) + rect(13.700, 3.500, 4.800, 17, 'currentColor', 1.500),
  next: solid('M2.500 6.200v11.600c0 .8.9 1.200 1.500.8l7.500-5.800v5c0 .8.9 1.200 1.500.8l8-6.100a.9.9 0 0 0 0-1.400l-8-6.100c-.6-.4-1.500 0-1.500.8v5L4 5.400c-.6-.4-1.500 0-1.500.8Z'),
  shuffle: ink('M3 7h3.500c5 0 6 10 11 10H21M3 17h3.500c1.800 0 3-1.200 4-2.900M13.500 9.900c1-1.700 2.200-2.900 4-2.900H21M18.500 4.500 21 7l-2.500 2.500M18.500 14.500 21 17l-2.500 2.500', 2.200),
  repeat: ink('M4 11V9.500A3.500 3.500 0 0 1 7.500 6H20M17 3l3 3-3 3M20 13v1.500a3.500 3.500 0 0 1-3.500 3.500H4M7 21l-3-3 3-3', 2.200),
  heart: solid(HEART), heartline: ink(HEART, 2),
  quote: ink(BUBBLE, 1.900) + solid('M7.800 13.200V10.700c0-1.500.8-2.500 2.300-2.900v1.300c-.6.2-.9.6-.9 1.200h.9v2.900ZM13.100 13.200V10.700c0-1.500.8-2.500 2.300-2.900v1.300c-.6.2-.9.6-.9 1.200h.9v2.900Z'),
  text: ink(BUBBLE, 1.900) + ink('M7.500 9h9M7.500 13h6', 1.800),
  air: ink('M6.200 17.500a8.500 8.500 0 1 1 11.600 0M9 13.800a4.600 4.600 0 1 1 6 0', 1.900) + solid('M12 13.500l5 7.500H7Z'),
  list: ink('M8.500 6H21M8.500 12H21M8.500 18H21', 2.200) + dot(4, 6, 1.500, 'currentColor') + dot(4, 12, 1.500, 'currentColor') + dot(4, 18, 1.500, 'currentColor'),
  low: solid('M4 9.500h3.500L13 5v14l-5.500-4.500H4Z'),
  high: solid('M2 9.500h3.500L10 5.500v13l-4.500-4H2Z') + ink('M13 9.500q1.800 2.500 0 5M16 7.500q3.200 4.500 0 9M19 5.500q4.600 6.500 0 13', 1.800),
  close: ink('M5.500 5.500l13 13M18.500 5.500l-13 13', 2.600),
  back: ink('M14.500 4.500 7 12l7.500 7.500', 2.600),
  chevron: ink('M9.500 4.500 17 12l-7.500 7.500', 3),
  down: ink('M5 9l7 6.500L19 9', 2.600),
  filter: ink('M4 7h16M7 12h10M10 17h4', 2.400),
  save: ink('M12 3.500v11M7 10.500l5 5 5-5M5 20.500h14', 2.700),
  trophy: solid('M7 3h10v7a5 5 0 0 1-10 0ZM11 14h2v3.500h3.500V21h-9v-3.500H11Z') + ink('M7 5H3.800c0 4 1.200 5.600 3.600 6M17 5h3.200c0 4-1.200 5.600-3.600 6', 1.900),
  lock: rect(5, 10.500, 14, 10.500, 'currentColor', 3) + ink('M8 11V8a4 4 0 0 1 8 0v3', 2.200),
  pin: solid('M8 3h8l-.8 6.500 3.300 4.500H13v6l-1 2-1-2v-6H5.500l3.300-4.500Z'),
  album: ring(12, 12, 8.800, 2.200) + dot(12, 12, 2.600, 'currentColor'),
  person: dot(12, 8, 4.300, 'currentColor') + solid('M3.500 21c0-5 3.800-7.500 8.500-7.500s8.500 2.500 8.500 7.500Z'),
  mic: rect(8.500, 2.500, 7, 12, 'currentColor', 3.500) + ink('M5 11.500a7 7 0 0 0 14 0M12 18.500V21.500', 2),
  wave: ink('M3 10v4M7.500 6.500v11M12 3.500v17M16.500 7.500v9M21 10.500v3', 2.400),
  rewind: solid('M20.500 5.500v13c0 .8-.9 1.200-1.500.8L9.500 12.800a1 1 0 0 1 0-1.600L19 4.700c.6-.4 1.500 0 1.500.8ZM4 5h2.600v14H4Z'),
  nowifi: ink('M4 4l16 16M2.500 9.500A14 14 0 0 1 7 6.800M10.500 5.700A14 14 0 0 1 21.500 9.500M6 13.200a9 9 0 0 1 4-2.300M15.500 11.800a9 9 0 0 1 2.500 1.400M9.500 16.700a4 4 0 0 1 4 -.7', 2) + dot(12, 19.500, 1.500, 'currentColor'),
  copy: rect(9, 9, 11, 11, 'none', 3, 'stroke="currentColor" stroke-width="2"') + ink('M15 5.500A2.500 2.500 0 0 0 12.500 4h-6A2.500 2.500 0 0 0 4 6.500v6A2.500 2.500 0 0 0 5.500 15', 2),
  share: ink('M12 15V3.500M8 7l4-4 4 4M6 11H5v9.500h14V11h-1', 2.200),
  check: ink('m5 12.500 4.500 4.500L19 7.500', 2.600),
};
const icon = (name, size = 24, cls = '') => svg('0 0 24 24', G[name], `class="ic ${cls}" width="${size}" height="${size}" aria-hidden="true"`);

// HowlStore's green pup, from Welcome.js (side) and PupFront.html (front): same shapes and colours.
const COAT = { body: '#62d946', dark: '#3a9c2d', cream: '#f4f1e4', nose: '#1e2619', collar: '#e0453a', tag: '#f5c542', ear: '#f2a99f' };
const shape = (d, fill) => `<path class="f" d="${d}" fill="${fill}"/>`;
const line = (d, color, width) => `<path class="l" d="${d}" stroke="${color}" style="--w:${width}"/>`;
const oval = (x, y, rx, ry, fill, turn = 0) => `<ellipse class="f" cx="${x}" cy="${y}" rx="${rx}" ry="${ry}" fill="${fill}" transform="rotate(${turn} ${x} ${y})"/>`;
const twice = (box, art, cls) => svg(box, `<g class="edge">${art}</g><g>${art}</g>`, `class="pup ${cls}" aria-hidden="true"`);
const leg = (x, far) => `<rect class="f" x="${x}" y="47" width="8.5" height="20" rx="4.25" fill="${far ? COAT.dark : COAT.body}"/>${oval(x + 6.5, 67.5, 6.5, 3.6, far ? COAT.dark : COAT.cream)}`;
const bentLeg = (x, far) => line(`M${x + 4} 46L${x - 2} 57L${x + 2} 66`, far ? COAT.dark : COAT.body, 8.5) + oval(x + 6, 67.5, 6.5, 3.6, far ? COAT.dark : COAT.cream);
const pupSide = () => twice('0 -6 114 80', bentLeg(37, true) + leg(77, true)
  + `<g class="tail">${line('M24 38C14 36 9 26 11 15', COAT.body, 6.5)}</g>`
  + shape('M20 42C20 31 30 28 44 29L70 29C82 29 90 35 90 44C90 53 83 57 72 57L34 57C25 57 20 51 20 42Z', COAT.body) + oval(83, 47, 6.5, 8, COAT.cream)
  + `<g transform="translate(84 33)">${shape('M15.5-17L11-30Q9-31.5 7.5-28.5L7-14Z', COAT.dark)}${oval(4, -11, 13, 12, COAT.body)}${shape('M-7-15L-4.5-35Q-1.5-37.5 1-34.5L8-19Z', COAT.body)}${shape('M-3.5-18L-2.2-31L4-20Z', COAT.ear)}`
  + oval(16, -6, 9, 6.5, COAT.cream) + shape('M14-2Q18.5 6 23-2Z', '#7a1f1f') + oval(18.5, 1.8, 2.4, 1.6, '#f2849a') + oval(24, -8.5, 3.4, 2.6, COAT.nose) + line('M15-1.5Q18.5 1 22-1.5', COAT.nose, 1.6)
  + oval(8.5, -14, 2.5, 2.5, COAT.nose) + oval(9.4, -14.9, .9, .9, '#fff') + line('M-9-1Q0 5 9 1', COAT.collar, 4) + oval(1, 4.500, 2.6, 2.6, COAT.tag) + '</g>' + bentLeg(30) + leg(70), 'side');
const eye = x => oval(x, -14, 2.5, 2.5, COAT.nose) + oval(x + .9, -14.9, .9, .9, '#fff');
const shut = x => line(`M${x - 3}-13Q${x}-10.5 ${x + 3}-13`, COAT.nose, 1.6);
const ear = (side, fold = 0) => `<g transform="scale(${side} 1) translate(-7.2 1.4) rotate(${-9 - fold} .5 -15)">${shape('M-7-15L-4.5-35Q-1.5-37.5 1-34.5L8-19Z', COAT.body)}${line('M-7-15L-4.5-35Q-1.5-37.5 1-34.5L8-19Z', COAT.body, 1.4)}${shape('M-3.5-18L-2.2-31L4-20Z', COAT.ear)}</g>`;
const frontCollar = '<ellipse class="f ring" cx="0" cy="-2" rx="11.5" ry="5.6"/>' + oval(0, 7.8, 2.6, 2.6, COAT.tag);
function pupFront(pose) {
  const sad = pose === 'sad', down = sad ? 2.4 : 0;
  const lips = line('M0-6.500V-3.200M-5-3.200Q-2.600-.6 0-3.200Q2.600-.6 5-3.200', COAT.nose, 1.4);
  const mouth = pose === 'happy' ? shape('M-4-2.500Q0 6.500 4-2.500Z', '#7a1f1f') + oval(0, .3, 2.2, 1.400, '#f2849a') + lips
    : sad ? line('M-3.400-1Q0-4.400 3.400-1', COAT.nose, 1.4) : lips;
  return twice('-27 -42 54 56', frontCollar + ear(1, sad ? 64 : 0) + ear(-1, sad ? 64 : 0)
    + oval(0, -11, 15.5, 12.5, COAT.body) + `<g transform="translate(0 ${down})">` + oval(0, -4.400, 9.500, 6.2, COAT.cream) + mouth + oval(0, -8.700, 3.6, 2.6, COAT.nose)
    + (pose === 'asleep' ? shut(-8.200) + shut(8.200) : eye(-8.200) + eye(8.200)) + '</g>', 'front');
}

// The whole pup from the front (StandingPup in RecapStory.swift), 54 x 84 with its neck at (27, 42).
const frontLeg = (x, far) => `<rect class="f" x="${x - 4.25}" y="14" width="8.5" height="20" rx="4.25" fill="${far ? COAT.dark : COAT.body}"/>${oval(x, 34.5, 5.6, 3.6, far ? COAT.dark : COAT.cream)}`;
const frontBody = line('M-8 21C-12 20-15.5 15-15.5 7', COAT.body, 6.5) + frontLeg(-12.5, true) + frontLeg(12.5, true)
  + shape('M-9-2C-13 5-15 12-14.5 18C-14 24-9 26 0 26C9 26 14 24 14.5 18C15 12 13 5 9-2Z', COAT.body) + frontLeg(-7) + frontLeg(7) + oval(0, 12, 7, 9, COAT.cream);
const innards = drawing => drawing.slice(drawing.lastIndexOf('</g><g>') + 7, drawing.lastIndexOf('</g></svg>'));
const pupStanding = (pose = 'happy') => twice('-27 -42 54 84', frontBody + innards(pupFront(pose)), 'standing');

// Cut-out stickers in a 100 x 100 box. The white edge is the same drawing again, thicker and all white.
const CUTS = {
  like: rect(4, 47, 27, 46, '#3f7a0a', 12) + dot(17.500, 80, 4, '#b8e986')
    + rect(32, 41, 50, 52, '#83cf1b', 18) + stroke('M49 55Q59 43 60 24', '#83cf1b', 26) + stroke('M68 50H84M68 66.500H86M66 83H82', '#83cf1b', 19)
    + stroke('M77 58.200H91M77 74.800H90', '#57980c', 4.500) + stroke('M54 38Q57 31 57 23', '#d0f78f', 7),
  clock: stroke('M27 81L20 90M73 81L80 90', '#d18b00', 15) + dot(50, 48, 44, '#ffbe0b') + dot(50, 48, 29, '#fffaf0')
    + stroke('M50 26V26.100M50 70V70.100M28 48H28.100M72 48H72.100', '#e0a100', 5.500) + stroke('M50 34V48L61 55', '#33260a', 8.500) + stroke('M14 40Q19 22 36 15', '#ffe98f', 6),
  save: stroke('M15 66V74Q15 85 26 85H74Q85 85 85 74V66', '#5b34c9', 20) + stroke('M27 86H73', '#8f6cf0', 5)
    + stroke('M50 16V40M24 39H76L50 62Z', '#a884ff', 14) + rect(35, 8, 30, 40, '#a884ff', 9) + path('M24 39H76L50 62Z', '#a884ff') + stroke('M43 18V34', '#dfd1ff', 6.500),
  bell: dot(50, 85, 13, '#b9570a') + stroke('M50 13V17', '#ffb02e', 14) + path('M50 14C28 14 22 30 22 45C22 58 17 62 13 68H87C83 62 78 58 78 45C78 30 72 14 50 14Z', '#ffb02e') + stroke('M15 73H85', '#e8841a', 16) + stroke('M36 31Q32 38 32 48', '#ffe2a8', 7),
  find: stroke('M63 63L84 84', '#e0453a', 15) + dot(42, 42, 32, '#2f7bff') + dot(42, 42, 22, '#d7ecff') + stroke('M30 40Q31 30 40 28', '#fff', 5),
  plug: stroke('M6 86Q10 68 24 64M94 14Q88 30 76 36', '#5a6272', 7) + `<g transform="rotate(-38 50 50)">` + rect(8, 34, 27, 32, '#e0453a', 8) + rect(34, 40, 13, 6, '#8a93a5', 2) + rect(34, 54, 13, 6, '#8a93a5', 2) + rect(65, 34, 27, 32, '#ff7a6e', 8) + rect(62, 40, 8, 6, '#5d120d', 2) + rect(62, 54, 8, 6, '#5d120d', 2) + '</g>',
  pin: stroke('M50 58V90', '#8a93a5', 6) + path('M33 12H67Q71 12 70 16L66 24V42Q79 48 78 60H22Q21 48 34 42V24L30 16Q29 12 33 12Z', '#e0453a') + stroke('M43 22V43', '#ff958b', 5),
};
// New drawings for Woof Music. WoofPlay has no heart or trophy.
Object.assign(CUTS, {
  heart: path('M50 90S8 64 8 36C8 20 19 11 31 11C40 11 47 16 50 24C53 16 60 11 69 11C81 11 92 20 92 36C92 64 50 90 50 90Z', '#ff4f79') + stroke('M84 40Q80 58 60 74', '#d9264f', 6) + stroke('M21 38Q20 26 32 23', '#ffc2d1', 7),
  trophy: stroke('M26 24H12Q11 46 30 49M74 24H88Q89 46 70 49', '#e08a00', 9) + rect(43, 56, 14, 22, '#e08a00', 3) + rect(29, 76, 42, 15, '#7a4b1d', 6) + path('M24 9H76V36Q76 64 50 64Q24 64 24 36Z', '#ffb61c') + star5(50, 34, 14, '#fff3cf') + stroke('M33 18V36', '#ffe08a', 6),
});
const EDGE = 16;
const widened = art => art.replace(/stroke-width="([\d.]+)"/g, (_, width) => `stroke-width="${+width + EDGE}"`);
const cut = (name, size, style = '') => svg('-10 -10 120 120', `<g class="edge" stroke-width="${EDGE}">${widened(CUTS[name])}</g><g>${CUTS[name]}</g>`, `class="cut" width="${size}" height="${size}" style="${style}" aria-hidden="true"`);

// The sleeping pup from the app's Pup.swift, as in the offline title.
const pupAsleep = (worn = '') => twice('6 14 114 66', line('M16 62C10 72 30 74 48 72', COAT.body, 6.5) + line('M28 62C30 42 92 42 94 60', COAT.body, 24) + line('M66 58L100 66.5', COAT.body, 9)
  + oval(44, 61.5, 7, 3.6, COAT.cream, -20) + oval(104, 66.5, 7, 4, COAT.cream) + `<g transform="translate(86 60) rotate(10)">${shape('M15.5-17L11-30Q9-31.5 7.5-28.5L7-14Z', COAT.dark)}${oval(4, -11, 13, 12, COAT.body)}${shape('M-7-15L-4.5-35Q-1.5-37.5 1-34.5L8-19Z', COAT.body)}${shape('M-3.5-18L-2.2-31L4-20Z', COAT.ear)}`
  + oval(16, -6, 9, 6.5, COAT.cream) + oval(24, -8.5, 3.4, 2.6, COAT.nose) + line('M15-1.5Q18.5 1 22-1.5', COAT.nose, 1.6) + line('M5-13Q8-10.5 11-13', COAT.nose, 1.6) + line('M-9-1Q0 5 9 1', COAT.collar, 4) + (worn ? '' : oval(1, 4.5, 2.6, 2.6, COAT.tag)) + '</g>', 'asleep').replace('</svg>', `${worn}</svg>`);

// Sticker labels, cover marks and the shortcut tiles, with WoofPlay's sizes.
const label = (text, size, style = '') => `<span class="slabel" style="--z:${size}px;${style}"><span>${text}</span></span>`;
const saved = size => cut('save', size, 'rotate:8deg');
const square = (size = 22) => `<span class="dl" role="img" aria-label="Downloaded" style="--z:${size}px">${icon('save', size * .6)}</span>`;
const SHORTCUTS = [['heart', 'Liked Songs', '246 songs', -6], ['trophy', 'My Top 100', 'Most played', 5], ['save', 'Downloads', '214 songs', -4]];
const shortcut = (n, { wide = false, size = wide ? 64 : 112, text = 15, off = false } = {}) => {
  const [name, title, count, tilt] = SHORTCUTS[n], sub = off && n < 2 ? 'Online only' : count;
  return `<span class="short ${wide ? 'wide' : ''} ${off && n < 2 ? 'off' : ''}">${cut(name, size, `rotate:${tilt}deg`)}<span>${label(title, text, wide ? '' : `rotate:${-tilt / 2}deg`)}<small>${sub}</small></span></span>`;
};
const miniPlayer = (i = 0, cls = '', tag = 'span', more = '') => `<${tag} class="mini glass ${cls}" ${more}>${art(i, 30, 6)}<span class="words"><b>${SONGS[i].title}</b><small>${SONGS[i].artist}</small></span><span class="hit tinted">${icon('pause', 19)}</span><u></u></${tag}>`;

// The sleeping pup of the Offline title. Its box is 106 x 54 units at .68.
const asleepArt = pupAsleep().match(/<g>(.*)<\/g><\/svg>$/s)[1];
const sleeper = (scale = .68) => `<span class="sleeper" style="width:${106 * scale}px;height:${54 * scale}px">${svg('10 22 106 54', asleepArt, 'class="pup flat" aria-hidden="true"')}<i>z</i><i>z</i><i>z</i></span>`;
const offlineTitle = (small = false) => `<h3 class="offtitle ${small ? 'small' : ''}">${sleeper(small ? .5 : .68)}<span>Offline</span></h3>`;

// App pieces. The ones with data-go open another screen on the Landscape page.
const button = (view, inner, cls = '', name = '', more = '') => `<button class="${cls}" data-go="${view}" ${name ? `aria-label="${name}"` : ''} ${more}>${inner}</button>`;
const hit = (name, size = 22, cls = '') => `<span class="hit ${cls}">${icon(name, size)}</span>`;
const bell = () => `<span class="hit">${icon('belline', 23)}<b class="count">3</b></span>`;
const account = '<span class="hit"><span class="avatar glass"><i>S</i></span></span>';
const icons = (plus = false) => `<div class="icons">${plus ? hit('plus') : ''}${bell()}${hit('recent')}${account}</div>`;
const chips = (names, picked = -1) => names.map((name, i) => `<span class="${i === picked ? 'on' : ''}">${name}</span>`).join('');
const MOODS = chips(['Energize', 'Relax', 'Focus', 'Commute', 'Party', 'Romance', 'Sleep']);
const KINDS = chips(['Playlists', 'Albums', 'Artists', 'Podcasts']);
const mini = (cls = '') => miniPlayer(0, cls, 'button', 'data-go="player" aria-label="Open the player"');

const TABS = [['home', 'Home'], ['library', 'Library'], ['explore', 'Explore']];
const tab = ([name, text], on, body) => ['home', 'library'].includes(name)
  ? button(name, body, on === name ? 'on' : '', text, on === name ? 'aria-current="page"' : '') : `<span>${body}</span>`;
const tabs = (on, named = true, withSearch = false) => `<div class="tabs glass">${[...TABS, ...(withSearch ? [['search', 'Search']] : [])].map(one => tab(one, on, icon(one[0], 21) + (named ? one[1] : ''))).join('')}</div>`;

const song = (i, size = 48, cls = '') => { const s = SONGS[i % SONGS.length]; return `<div class="song ${cls}">${art(s.i, size)}<span class="words"><b>${s.title}</b><small>${s.artist} • ${s.dur}</small></span>${s.dl ? saved(28) : ''}</div>`; };
const songs = (count, size, cls, from = 0) => [...Array(count)].map((_, i) => song(i + from, size, cls)).join('');
const keep = () => `<div class="keep"><span class="fan">${[9, 8, 5].map(i => art(i, 60, 10)).join('')}</span><span class="words"><b>Keep Listening</b><small>Tap to spread</small></span></div>`;
const pick = i => `<div class="pick">${art(i, 0)}<b>${SONGS[i].title}</b>${SONGS[i].dl ? saved(28) : ''}${i === 0 ? cut('pin', 32, 'rotate:-16deg').replace('class="cut"', 'class="cut pinned"') : ''}</div>`;
const picks = (count, columns) => `<div class="picks" style="--n:${columns}">${[...Array(count)].map((_, i) => pick(i)).join('')}</div>`;
const blur = i => `<div class="blur">${art(i, 0, 0)}</div>`;
const actions = `<div class="btns"><span class="gb glass">${icon('more', 20)}</span><span class="gb glass">${icon('shuffle', 20)}</span><span class="gb big glass">${icon('play', 25)}</span></div>`;

const stickers = (options = {}) => [0, 1, 2].map(n => shortcut(n, options)).join('');
const strip = `<div class="icons">${bell()}${hit('recent')}${account}</div>`;
const offlineHome = `<div class="hdr">${offlineTitle()}${strip}</div>`;
const bottomBar = `<div class="bottombar">${miniPlayer(0)}<div>${tabs('home')}<span class="roundtab glass">${icon('search', 26)}</span></div></div>`.replaceAll('<button', '<span').replaceAll('</button>', '</span>').replace(/ data-go="\w+"/g, '').replace(/ aria-(label|current)="\w+"/g, '');
const offlinePage = game => `<div class="up"><div class="pad">${offlineHome}<div class="game">${game}</div><div class="three after-game">${stickers()}</div>${bottomBar}</div></div>`;

// The mockup page's own controls: "name" is a radio group, and "pick" runs for each choice.
function choices(el, name, options, pick, first = options[0][0]) {
  el.innerHTML = options.map(([value, text]) => `<label><input type="radio" name="${name}" value="${value}" ${value === first ? 'checked' : ''}><span>${text}</span></label>`).join('');
  el.addEventListener('change', event => pick(event.target.value));
}
function lookButton(button) {
  const root = document.documentElement;
  const set = dark => { root.classList.toggle('dark', dark); button.textContent = dark ? 'Light mode' : 'Dark mode'; };
  button.addEventListener('click', () => set(!root.classList.contains('dark')));
  set(new URLSearchParams(location.search).get('look') !== 'light');
}
// Shrinks each drawn screen to the room it has, and lets a big window enlarge it a little.
function fit(boxes, width, most = 1) {
  const watch = new ResizeObserver(entries => entries.forEach(({ target }) => {
    const zoom = Math.min(most, target.clientWidth / (target.dataset.width || width));
    if (target.firstElementChild) target.firstElementChild.style.zoom = zoom;
  }));
  boxes.forEach(box => watch.observe(box));
}
