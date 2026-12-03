// Desktop layouts: the first five, three that combine Dock with Board, five that extend Lift, and Merged (Parts with Yours). Covers, icons, stickers and sample songs come from Kit.js
// (a copy of WoofMusic's). Everything is drawn from `st`; a click runs one entry of DO.
{
const all = (s, r = document) => [...r.querySelectorAll(s)];
const out = document.getElementById('out');

Object.assign(G, {
  min: ink('M5 12h14', 2),
  max: rect(5.5, 5.5, 13, 13, 'none', 3, 'stroke="currentColor" stroke-width="2"'),
  expand: ink('M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7', 2),
  up: ink('M5 15.500 12 9l7 6.500', 2.6),
  small: rect(7, 7, 10, 10, 'currentColor', 2.5), wide: rect(2.5, 7, 19, 10, 'currentColor', 2.5), tall: rect(7, 2.5, 10, 19, 'currentColor', 2.5), large: rect(2.5, 2.5, 19, 19, 'currentColor', 3),
  board: rect(3, 3, 8, 11, 'currentColor', 2.5) + rect(13, 3, 8, 6, 'currentColor', 2.5) + rect(3, 16, 8, 5, 'currentColor', 2) + rect(13, 11, 8, 10, 'currentColor', 2.5),
  thumb: ink('M7.500 11v9H5a1.800 1.800 0 0 1-1.800-1.800v-5.400A1.800 1.800 0 0 1 5 11ZM7.500 11l3.800-7.800c1.700 0 2.700 1.300 2.400 3L13.100 10h5.200a2 2 0 0 1 2 2.400l-1.200 6a2 2 0 0 1-2 1.600H7.500', 1.9),
  gear: ring(12, 12, 3.2, 2) + ink('M12 3v3M12 18v3M3 12h3M18 12h3M5.600 5.600l2.200 2.200M16.200 16.200l2.200 2.200M18.400 5.600l-2.200 2.200M7.800 16.200l-2.200 2.200', 2),
});

const LYRICS = ['The harbor lights are folding up', 'I packed my coat, I packed your cup', 'We take the slow way over', 'Nobody waits, and nobody is late', 'The water hums beneath the floor', 'Another mile, another shore',
  'You hum along and lose the tune', 'The tea goes cold beneath the moon', 'We take the slow way over', 'The gulls have nothing new to say', 'So let the morning find its way', 'We take the slow way home'];
const MIXES = [['Flow', 'Your favorites, endlessly', 'wave', '#5c59d6'], ['On Repeat', 'Last 30 days', 'repeat', '#b83a30'], ['Rewind', 'From earlier', 'rewind', '#237878'], ['Ines Quillon Mix', 'Songs you play', 'person', '#8f5a10']];
const FRESH = [['Lamp Oil', 'Velda Mossgrove', 'Single', '2 hours ago', 8], ['Teaspoon Weather', 'Pollen & Toast', 'Album', 'Yesterday', 11], ['Ladder Songs', 'The Borrowed Ladders', 'EP', '2 days ago', 2], ['Dial Tone Summer', 'Lantern Dentists', 'Single', '4 days ago', 7], ['Paper Boats', 'Ines Quillon', 'Album', '6 days ago', 0]];
const GENRES = [['Pop', '#b83a6b'], ['Rock', '#a5392c'], ['Electronic', '#4b52c9'], ['Jazz', '#8f5a10'], ['Folk', '#2e6a34'], ['Classical', '#5a5f73'], ['Hip-hop', '#7a3fa0'], ['Ambient', '#237878']];
const COMMENTS = [['Juno', 'The line about the tea going cold gets me every time.', 9], ['Ravi', 'Best played on an actual ferry. Tested.', 5], ['Mika', 'That bass at 1:33 is so warm.', 3], ['Oskar', 'This got me through every rainy Monday this year.', 7]];
const MOOD = ['Energize', 'Relax', 'Focus', 'Commute', 'Party', 'Romance', 'Sleep', 'Podcasts'];
const ARTISTS = [...new Set(SONGS.map(s => s.artist))].map(name => ({ title: name, sub: 'Artist', i: SONGS.find(s => s.artist === name).i, round: true }));
const ALBUMS = FRESH.map(([title, artist, , , i]) => ({ title, sub: artist, i }));
const PODS = [['Crumbs', 'Weekly', 5], ['Night Bus Stories', 'Every Friday', 6], ['Knots & Cranes', 'Monthly', 3]].map(([title, sub, i]) => ({ title, sub, i }));
const SPECIAL = [['heart', 'Liked Songs', '246 songs'], ['trophy', 'My Top 100', 'Most played'], ['save', 'Downloads', '214 songs']];
const RECENT = ['moss', 'window', 'tin kettle'];
// Yours: each tile on the board and its shape. The default board fills 4 by 3 cells.
const MINE = [['picks', 'large'], ['queue', 'tall'], ['lyrics', 'small'], ['keep', 'small'], ['releases', 'wide'], ['mixes', 'small'], ['genres', 'small']];
const SPARE = ['saved', 'playlists', 'artists', 'albums', 'pods', 'history', 'trending', 'discover'];
const SHAPES = { small: [1, 1], wide: [1, 2], tall: [2, 1], large: [2, 2] };
// Merged: the board's first tiles.
const START = [['picks', 'large'], ['queue', 'tall'], ['lyrics', 'small'], ['keep', 'small'], ['playlists', 'wide'], ['mixes', 'small'], ['genres', 'small']];
// Like the app's fetch_recent_songs: each song once, the latest play first.
// ponytail: here a song counts as soon as you leave it. The app's history only counts 30 seconds or more.
const HEARD = [[8, 'Today', '12 min ago'], [5, 'Today', '16 min ago'], [10, 'Today', '19 min ago'], [4, 'Today', '2 hr ago'], [9, 'Yesterday', '9:40 PM'], [6, 'Yesterday', '9:36 PM'], [7, 'Yesterday', '8:15 AM'], [11, 'Yesterday', '8:11 AM'], [3, 'Earlier', 'Saturday'], [2, 'Earlier', 'Saturday'], [1, 'Earlier', 'Friday']].map(([i, day, at]) => ({ i, day, at }));
const LINE = 11; // Seconds each lyric line lasts.

const st = {
  view: 'all', page: 'home', from: 'home', list: 0, now: 0, on: false, t: 25, speed: 1, liked: new Set([0, 3, 7]),
  panel: 'lyrics', peek: false, full: false, search: false, q: '', pop: '', mood: -1, kind: 'Playlists',
  place: 'playlists', entry: { home: 1, explore: 0, playlists: 3, albums: 0, artists: 0, podcasts: 0 }, side: 'queue',
  stage: 'open', tile: '', sheet: false, toast: '', lift: '', was: '', find: '', edit: false, mine: MINE, board: START, undo: null, heard: HEARD,
  genre: -1, searches: ['moss', 'window', 'tin kettle', 'late kitchen', 'ines quillon'], only: 'All', slots: ['home', 'queue', 'library', 'releases', 'lyrics', 'keep', 'explore'],
};
const asked = location.hash.slice(1);

// ---- Small pieces ----
const secs = d => d.split(':').reduce((a, b) => a * 60 + +b, 0);
const clock = t => `${t / 60 | 0}:${String(t % 60 | 0).padStart(2, '0')}`;
const tint = i => COVERS[i % COVERS.length][0];
const song = () => SONGS[st.now];
const length = () => secs(song().dur);
const line = () => Math.min(LYRICS.length - 1, st.t / LINE | 0);
const esc = text => text.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`);
const act = (what, inner, cls = '', name = '', more = '') => `<button class="${cls}" data-do="${what}" ${name ? `aria-label="${esc(name)}" title="${esc(name)}"` : ''} ${more}>${inner}</button>`;
const ib = (what, glyph, name, cls = '', size = 20, more = '') => act(what, icon(glyph, size), `ib ${cls}`, name, more);
const no = what => `toast:${what} isn’t part of this mockup.`;
const cv = (i, cls = '') => `<i class="cv ${cls}">${svg('0 0 100 100', COVERS[i % COVERS.length][1], 'preserveAspectRatio="xMidYMid slice" aria-hidden="true"')}</i>`;
const words = (a, b) => `<span class="words"><b>${a}</b><small>${b}</small></span>`;
const turn = (list, by) => list.map((_, k) => list[(k + by) % list.length]);
const songsOf = i => turn(SONGS, i * 3).slice(0, 11);
const picksNow = () => turn(SONGS, (st.mood + 1) * 2);
const like = (i, size = 20) => ib(`like:${i}`, st.liked.has(i) ? 'heart' : 'heartline', st.liked.has(i) ? 'Remove like' : 'Like', st.liked.has(i) ? 'red' : '', size, `aria-pressed="${st.liked.has(i)}"`);
const seg = (what, items, on, cls = '') => `<div class="seg ${cls}">${items.map(([key, text, glyph]) => act(`${what}:${key}`, (glyph ? icon(glyph, 20) : '') + `<span>${text}</span>`, '', '', `aria-pressed="${on === key}"`)).join('')}</div>`;
const PAGES = [['home', 'Home', 'home'], ['library', 'Library', 'library'], ['explore', 'Explore', 'explore']];
const here = () => st.search || st.q ? '' : st.view === 'swap' ? st.slots[0] : st.page === 'list' ? 'library' : st.page;
const field = (cls = '') => `<label class="field ${cls}">${icon('search', 18)}<input type="search" data-search value="${esc(st.q)}" placeholder="Songs, artists, playlists" aria-label="Search"></label>`;
let drawing = ''; // The layout being drawn. In the overview, that isn't st.view.
const cluster = () => `<div class="cluster">${act('pop:bell', icon('belline', 21) + '<b class="count">3</b>', 'ib', 'New releases, 3 new', `aria-expanded="${st.pop === 'bell'}"`)}${ib('pop:recent', 'recent', 'History', '', 21, `aria-expanded="${st.pop === 'recent'}"`)}${act('pop:me', '<i class="face">W</i>', 'ib', 'Profile', `aria-expanded="${st.pop === 'me'}"`)}</div>`;
const controls = () => `<div class="winbtns">${ib(no('Minimising'), 'min', 'Minimise', '', 15)}${ib(no('Maximising'), 'max', 'Maximise', '', 15)}${ib(no('Closing the window'), 'close', 'Close', 'shut', 13)}</div>`;
const corner = () => `<div class="corner">${cluster()}${controls()}</div>`;
const pop = () => !st.pop ? '' : `<div class="pop glass">${{
  bell: () => '<h3>New Releases</h3>' + FRESH.slice(0, 4).map(([title, who, kind, when, i]) => act(`play:${i}`, cv(i) + words(title, `${who}, ${when.toLowerCase()}`), 'line')).join(''),
  recent: () => '<h3>History</h3>' + ((drawing === 'merged' ? st.heard.map(x => SONGS[x.i]) : turn(SONGS, 5)).slice(0, 5).map(s => act(`play:${s.i}`, cv(s.i) + words(s.title, s.artist), 'line')).join('') || '<p class="hint">Songs show up here after you play them.</p>'),
  me: () => `<div class="who"><i class="face big">W</i>${words('Woofer', '1,284 hours of music')}</div>` + [['trophy', 'Recap and badges'], ['person', 'Listen Together'], ['copy', 'Switch account'], ['gear', 'Settings']].map(([glyph, text]) => act(no(text), icon(glyph, 20) + `<span>${text}</span>`, 'line')).join(''),
}[st.pop]()}</div>`;

// ---- Player pieces ----
const name = (big = '') => `<div class="name ${big}">${words(song().title, song().artist)}${like(st.now, 24)}${ib(no('The song menu'), 'more', 'More', '', 22)}</div>`;
const lyric = () => '<p class="lyricline" data-lyric></p>';
const range = () => `<input class="seek" type="range" min="0" max="${length()}" value="${st.t | 0}" aria-label="Position in the song">`;
const seek = () => `<div class="seekbox">${range()}<div class="times"><span data-t></span>${act('speed', `${st.speed}×`, 'speed', 'Playback speed')}<span data-left></span></div></div>`;
const playing = (size, cls = '') => ib('toggle', st.on ? 'pause' : 'play', st.on ? 'Pause' : 'Play', cls, size);
const transport = (size = 36) => `<div class="transport">${ib('prev', 'next', 'Previous', 'flipped', size * .8)}${playing(size, 'go')}${ib('next', 'next', 'Next', '', size * .8)}</div>`;
const lyrics = () => `<div class="ly" data-keep="ly">${LYRICS.map((text, k) => act(`seek:${k * LINE}`, text, k === line() ? 'now' : '', '', `data-line="${k}"`)).join('')}</div>`;
const upNext = () => `<div class="list" data-keep="queue">${turn(SONGS, st.now).map((s, k) => row(s.i, k === 0 ? 'now' : '')).join('')}</div>`;
const comments = () => `<div class="list talk">${COMMENTS.map(([who, text, i]) => `<article>${cv(i, 'round')}<p><b>${who}</b>${text}</p></article>`).join('')}</div>`;
const panelBody = which => ({ lyrics, queue: upNext, comments })[which]();
const PANELS = [['lyrics', 'Lyrics'], ['queue', 'Up Next'], ['comments', 'Comments']];
const panel = (cls = '', tabs = PANELS, open = true) => {
  const at = tabs.some(tab => tab[0] === st.panel) ? st.panel : tabs[0][0];
  return `<section class="panel ${cls}">${seg('panel', tabs, open && at)}${panelBody(at)}</section>`;
};
const later = () => turn(SONGS, st.now).slice(1);
// Merged's two cards. In the now playing panel only one is open, and the other is folded to its top row.
// Like the app's card, Up Next starts after the current song.
const queueCard = folded => `<section class="panel queuecard"><h2>${folded ? act('peek', `Up Next${icon('up', 14)}`, '', '', 'aria-expanded="false"') : 'Up Next'}</h2><div class="list" data-keep="queue">${later().map(s => row(s.i)).join('')}</div></section>`;
const twoCards = small => `<div class="twocards" ${small ? `data-open="${st.peek ? 'talk' : 'queue'}"` : ''}>${panel('', PANELS.filter(tab => tab[0] !== 'queue'), !small || st.peek)}${queueCard(small && st.peek)}</div>`;
const full = () => `<div class="full">${cv(st.now, 'bleed vt-cover')}<div class="deck">${name('big')}${lyric()}${seek()}${transport(46)}</div>${drawing === 'merged' ? twoCards() : panel()}${ib('full', 'down', 'Close the player', 'shutfull glass', 22)}</div>`;

// ---- Page pieces ----
const row = (i, cls = '') => { const s = SONGS[i]; return `<div class="row ${cls || (st.now === i ? 'now' : '')}">${act(`play:${i}`, cv(i) + words(s.title, s.artist), 'main')}<span class="by">${s.artist}</span><span class="dur">${s.dur}</span>${like(i)}</div>`; };
const part = (title, inner, cls = '') => `<section class="part ${cls}"><h2>${title}</h2>${inner}</section>`;
const tile = i => act(`play:${i}`, cv(i) + `<b>${SONGS[i].title}</b>`, `pick ${st.now === i ? 'now' : ''}`);
const picks = (count = 12) => `<div class="picks">${picksNow().slice(0, count).map(s => tile(s.i)).join('')}</div>`;
const moods = () => `<div class="chips" data-keep="moods">${MOOD.map((text, k) => act(`mood:${k}`, text, '', '', `aria-pressed="${st.mood === k}"`)).join('')}</div>`;
const left = (i, share) => act(`play:${i}`, cv(i) + `<u style="--p:${share}%"></u>`, 'part-played', `Resume ${SONGS[i].title}`);
const keepBody = () => `<div class="resume">${left(6, 62)}${words(SONGS[6].title, '1 min left')}${ib('play:6', 'play', `Resume ${SONGS[6].title}`, 'accent', 22)}</div><div class="strip">${[[8, 40], [5, 75], [9, 22], [11, 55]].map(([i, p]) => left(i, p)).join('')}</div>`;
const keep = () => `<section class="card keeping"><h2>Keep Listening</h2>${keepBody()}</section>`;
const freshBody = () => `<div class="fresh">${FRESH.map(([title, who, kind, when, i]) => act(`play:${i}`, `${cv(i)}<span class="over">${cv(i + 3, 'round')}${words(title, who)}</span><small>${kind}, ${when.toLowerCase()}</small>`, 'new', '', `style="--c:${tint(i)}"`)).join('')}</div>`;
const fresh = () => `<section class="card"><h2>New Releases <b class="badge">3 new</b></h2>${freshBody()}</section>`;
const mixes = () => `<div class="mixes">${MIXES.map(([title, sub, glyph, color], k) => act(`play:${k * 2 + 1}`, icon(glyph, 84) + words(title, sub), 'mix', '', `style="--c:${color}"`)).join('')}</div>`;
const square2 = (x, what) => act(what, cv(x.i, x.round ? 'round' : '') + words(x.title, x.sub || `${x.count} songs`), 'cell');
const discover = () => `<div class="grid big">${turn(SONGS, 4).slice(0, 5).map(s => square2({ i: s.i, title: s.title, sub: s.artist }, `play:${s.i}`)).join('')}</div>`;
const genres = () => `<div class="genres">${GENRES.map(([text, color], k) => act(drawing === 'merged' ? `genre:${k}` : no(`The ${text} page`), text, '', '', `style="--c:${color}"`)).join('')}</div>`;
const stickers3 = () => `<div class="stickers">${SPECIAL.map(([glyph, text, sub], k) => act(`list:${[2, 6, 4][k]}:${k}`, cut(glyph, 88, `rotate:${[-6, 5, -4][k]}deg`) + label(text, 15, `rotate:${[3, -2, 2][k]}deg`) + `<small>${sub}</small>`)).join('')}</div>`;
const KINDS2 = { Playlists: () => LISTS.map(l => [l, `list:${l.i2}`]), Albums: () => ALBUMS.map(a => [a, `play:${a.i}`]), Artists: () => ARTISTS.map(a => [a, `play:${a.i}`]), Podcasts: () => PODS.map(a => [a, `play:${a.i}`]) };
LISTS.forEach((l, k) => { l.i2 = k; });
// Merged moves Library's and Explore's filters beside the page title, where Home has its own.
const kinds = () => `<div class="chips" data-keep="kinds">${Object.keys(KINDS2).map(k => act(`kind:${k}`, k, '', '', `aria-pressed="${st.kind === k}"`)).join('')}${act(no('New Playlist'), icon('plus', 16) + 'New Playlist', 'withicon')}</div>`;
const genreChips = () => `<div class="chips" data-keep="genres" role="group" aria-label="Moods and genres">${GENRES.map(([text], k) => act(`genre:${k}`, text, '', '', `aria-pressed="${st.genre === k}"`)).join('')}</div>`;
const libraryPage = () => `<div class="libtop">${stickers3()}</div>${drawing === 'merged' ? '' : kinds()}<div class="grid">${KINDS2[st.kind]().map(([x, what]) => square2(x, what)).join('')}</div>`;
const genrePage = k => part(`${GENRES[k][0]} favorites`, `<div class="rows2">${turn(SONGS, k + 1).slice(0, 8).map(s => row(s.i)).join('')}</div>`) + part(`${GENRES[k][0]} playlists`, `<div class="grid">${turn(LISTS, k + 2).slice(0, 6).map(l => square2(l, `list:${l.i2}`)).join('')}</div>`) + part(`New in ${GENRES[k][0]}`, `<div class="grid">${turn(ALBUMS, k).map(a => square2(a, `play:${a.i}`)).join('')}</div>`);
const explorePage = () => drawing === 'merged' && st.genre >= 0 ? genrePage(st.genre) : part('New albums & singles', freshBody()) + (drawing === 'merged' ? '' : part('Moods & genres', genres())) + part('Trending', `<div class="rows2">${turn(SONGS, 2).slice(0, 8).map(s => row(s.i)).join('')}</div>`);
const heading = () => st.special === undefined ? LISTS[st.list] : { title: SPECIAL[st.special][1], count: null, i: LISTS[st.list].i };
const hero = () => { const l = heading(); return `<div class="hero">${st.special === undefined ? cv(l.i) : `<i class="cv sticker">${cut(SPECIAL[st.special][0], 130, 'rotate:-6deg')}</i>`}<div><h2>${l.title}</h2><p>${l.count ? `${l.count} songs` : SPECIAL[st.special][2]}</p><div class="btns">${act(`play:${songsOf(st.list)[0].i}`, icon('play', 18) + 'Play', 'cta')}${ib(`play:${songsOf(st.list).at(st.special === undefined && LISTS[st.list].songs ? -1 : 4).i}`, 'shuffle', 'Shuffle', 'fill')}${ib(no('Downloading'), 'save', 'Download', 'fill')}${ib(no('The playlist menu'), 'more', 'More', 'fill')}</div></div></div>`; };
const listPage = () => `${hero()}<div class="rows table">${songsOf(st.list).map(s => row(s.i)).join('')}</div>`;
const found = () => {
  const q = st.q.trim().toLowerCase();
  if (!q) return part('Browse', genres());
  const hits = SONGS.filter(s => `${s.title} ${s.artist}`.toLowerCase().includes(q)), lists = LISTS.filter(l => l.title.toLowerCase().includes(q));
  return (hits.length ? part('Songs', `<div class="rows2">${hits.map(s => row(s.i)).join('')}</div>`) : '')
    + (lists.length ? part('Playlists', `<div class="grid">${lists.map(l => square2(l, `list:${l.i2}`)).join('')}</div>`) : '')
    || `<p class="none">Nothing matches “${esc(st.q)}”. Try a shorter word, like “moss”.</p>`;
};
const results = () => `<div data-results>${found()}</div>`;
const content = home => st.search || st.q ? results() : { home, explore: explorePage, library: libraryPage, list: listPage }[st.page]();
const title = () => st.search || st.q ? 'Search' : st.page === 'list' ? 'Library' : PAGES.find(p => p[0] === st.page)[1];
const back = () => st.page === 'list' && !st.search && !st.q ? ib('back', 'back', 'Back', 'fill', 18) : '';
const scroller = (inner, cls = '') => `<div class="scroll ${cls}" data-keep="page ${st.page} ${st.page === 'list' ? st.list : st.page === 'explore' ? st.genre : ''} ${st.search}">${inner}</div>`;

// ---- The dock and its top bar ----
// first and last: the round buttons. player and others: what the mini player and +2 open.
// again: pressing the current tab once more opens its panel. next: the mini player can show the next song.
// recents: the middle shows the songs you just played, so the newest sits beside the player.
// Its player panel lists Up Next, so the mini player shows how much is left instead of the next song.
const shelfHTML = () => `<div class="pins heard" role="group" aria-label="Recently played">${act('lift:recent', icon('recent', 24) + '<span class="tip">Recently played</span>', 'clock', '', `aria-label="Recently played" aria-expanded="${st.lift === 'recent'}"`)}${st.heard.slice(0, 8).reverse().map(({ i }) => act(`play:${i}`, cv(i) + `<span class="tip">${SONGS[i].title}<small>${SONGS[i].artist}</small></span>`, '', '', `data-song="${i}" aria-label="Play ${esc(SONGS[i].title)} by ${esc(SONGS[i].artist)}"`)).join('') || '<small class="quiet">Nothing played yet</small>'}</div>`;
const dockbar = ({ first = '', last, player = 'full', others = 'all', again = false, next = false, recents = false } = {}) => {
  const now = PAGES.find(p => p[0] === (st.page === 'list' ? 'library' : st.page));
  const tab = ([key, text, glyph]) => { const more = again && here() === key && st.page === key; return act(`${more ? 'lift' : 'go'}:${key}`, icon(glyph, 24) + `<span>${text}</span>${more ? icon('up', 11, 'moretab') : ''}`, 'tab', '', `${here() === key ? 'aria-current="page"' : ''} ${more ? `aria-expanded="${st.lift === key}" title="More from ${text}"` : ''}`); };
  const rest = later(), coming = rest[0];
  const pins = LISTS.map((l, k) => act(`list:${k}`, cv(l.i) + `<span class="tip">${l.title}</span>`, '', '', st.page === 'list' && st.special === undefined && st.list === k ? 'aria-current="page"' : '')).join('');
  return `<div class="dockrow">${first}<nav class="dock glass vt-dock" aria-label="Main">
    ${st.search ? `<div class="tabs">${act('search', icon(now[2], 24) + `<span>${now[1]}</span>`, 'tab')}</div>${field('grow')}` : `<div class="tabs">${PAGES.map(tab).join('')}</div>${recents ? shelfHTML() + dockFind(now) : `<div class="pins">${pins}${act(others, '', 'others', 'All playlists')}</div>`}`}
    <div class="minip" data-now="${st.now}">${act(player, cv(st.now, 'vt-cover') + words(song().title, song().artist), 'main', 'Open the player')}${ib('prev', 'next', 'Previous', 'flipped', 20)}${playing(24)}${ib('next', 'next', 'Next', '', 20)}<u data-fill></u>${next ? `<div class="nextup">${recents
      ? icon('list', 24) + words(`${rest.length} songs left`, `${Math.round(rest.reduce((sum, s) => sum + secs(s.dur), 0) / 60)} minutes`) + ib('lift:song', 'down', 'Close the player', '', 20)
      : cv(coming.i) + words(coming.title, `Up next, ${coming.artist}`) + ib('next', 'next', 'Skip to this song', '', 20)}</div>` : ''}</div>
  </nav>${last ?? ib('search', st.search ? 'close' : 'search', st.search ? 'Close search' : 'Search', 'glass round vt-search', st.search ? 20 : 26)}</div>`;
};
const filters = () => st.search || st.tile ? '' : st.page === 'home' ? moods() : drawing !== 'merged' ? '' : { library: kinds, explore: genreChips }[st.page]?.();
const topbar = () => `<header class="bar">${back()}<h1>${title()}</h1>${filters() || '<span class="gap"></span>'}${corner()}</header>`;
const dockHome = () => `<div class="duo">${keep()}${fresh()}</div>${part('Quick Picks', picks(12))}${part('Your Mixes', mixes())}${part('Daily Discover', discover())}`;

// ---- Tiles: title, small view, large view, picture in Board's strip ----
const some = (n, from = 1) => turn(SONGS, st.now + from).slice(0, n);
const rowsOf = songs => `<div class="list">${songs.map(s => row(s.i)).join('')}</div>`;
const crow = (items, what = x => `play:${x.i}`) => `<div class="crow">${items.map(x => act(what(x), cv(x.i, x.round ? 'round' : '') + words(x.title, x.sub || `${x.count} songs`))).join('')}</div>`;
const asCovers = songs => songs.map(s => ({ i: s.i, title: s.title, sub: s.artist }));
const kindGrid = kind => `<div class="grid">${KINDS2[kind]().map(([x, what]) => square2(x, what)).join('')}</div>`;
const libraryOrList = () => st.page === 'list' ? ib('back', 'back', 'All playlists', 'fill backin', 18) + listPage() : libraryPage();
const TILES = {
  np: ['Now Playing', () => `${cv(st.now, 'bleed')}<div class="deck">${name()}${lyric()}${seek()}${transport(38)}</div>`, () => `${cv(st.now, 'bleed')}<div class="deck">${name('big')}${lyric()}${seek()}${transport(46)}</div>${panel()}`, () => cv(st.now)],
  picks: ['Quick Picks', () => picks(12), () => moods() + picks(12) + part('Your Mixes', mixes()) + part('Daily Discover', discover()), () => cv(picksNow()[0].i)],
  keep: ['Keep Listening', () => `<div class="keeping">${keepBody()}</div>`, () => `<div class="keeping">${keepBody()}</div>` + part('History', `<div class="rows">${turn(SONGS, 5).slice(0, 7).map(s => row(s.i)).join('')}</div>`), () => cv(6)],
  queue: ['Up Next', () => rowsOf(some(9)), upNext, () => cv(some(1)[0].i)],
  lists: ['Playlists', () => `<div class="covers">${LISTS.map((l, k) => act(`list:${k}`, cv(l.i) + `<span>${l.title}</span>`)).join('')}</div>`, libraryOrList, () => cv(LISTS[0].i)],
  lyrics: ['Lyrics', lyrics, lyrics, () => `<i class="cv plain">${icon('quote', 22)}</i>`],
  saved: ['Saved', stickers3, libraryPage, () => `<i class="cv sticker">${cut('heart', 38)}</i>`],
  fresh: ['New Releases', () => `<div class="list">${FRESH.slice(0, 2).map(([t2, who, , , i]) => `<div class="row">${act(`play:${i}`, cv(i) + words(t2, who), 'main')}</div>`).join('')}</div>`, freshBody, () => cv(FRESH[0][4])],
  explore: ['Explore', genres, explorePage, () => `<i class="cv plain">${icon('explore', 22)}</i>`],
  // Only in the layouts that combine Dock and Board.
  home: ['Home', () => picks(4), () => moods() + part('Quick Picks', picks(12)) + part('Your Mixes', mixes()) + part('Daily Discover', discover())],
  library: ['Library', stickers3, libraryOrList],
  releases: ['New Releases', () => crow(ALBUMS), () => freshBody() + part('From artists you play', `<div class="rows2">${turn(SONGS, 6).slice(0, 8).map(s => row(s.i)).join('')}</div>`)],
  mixes: ['Your Mixes', mixes, () => mixes() + part('Daily Discover', discover())],
  playlists: ['Playlists', () => crow(LISTS, l => `list:${l.i2}`), () => kindGrid('Playlists')],
  albums: ['Albums', () => crow(ALBUMS), () => kindGrid('Albums')],
  artists: ['Artists', () => crow(ARTISTS.slice(0, 6)), () => kindGrid('Artists')],
  pods: ['Podcasts', () => crow(PODS), () => kindGrid('Podcasts')],
  history: ['Recently Played', () => rowsOf(st.heard.map(x => SONGS[x.i])), () => `<div class="rows table">${st.heard.map(x => row(x.i)).join('')}</div>`],
  newest: ['New albums & singles', freshBody, () => freshBody() + part('All albums', kindGrid('Albums'))],
  genres: ['Moods & genres', genres, genres],
  trending: ['Trending', () => rowsOf(turn(SONGS, 2).slice(0, 9)), () => `<div class="rows table">${turn(SONGS, 2).map(s => row(s.i)).join('')}</div>`],
  discover: ['Daily Discover', () => crow(asCovers(turn(SONGS, 4).slice(0, 5))), () => `<div class="grid">${turn(SONGS, 4).map(s => square2({ i: s.i, title: s.title, sub: s.artist }, `play:${s.i}`)).join('')}</div>`],
};
// `what` is what a click on the tile's title does. An empty one makes it a plain heading.
const tileOf = (key, size = '', what = `tile:${size ? '' : key}`, glyph = size ? 'close' : 'expand', more = {}) => {
  const top = `<span>${TILES[key][0]}</span>${['fresh', 'releases'].includes(key) ? '<b class="badge">3 new</b>' : ''}`;
  return `<section class="tile t-${key} ${size} ${st.raised === key ? 'raised' : ''} ${more.cls || ''}" data-tile="${key}" style="--vt:t-${key};${more.style || ''}" ${more.attrs || ''}>${what ? `<button class="th" data-do="${what}" ${what.startsWith('tile') ? `aria-expanded="${!!size}"` : ''}>${top}${icon(glyph, glyph === 'close' ? 14 : 15, glyph === 'back' ? 'turned' : '')}</button>` : `<h1 class="th">${top}</h1>`}<div class="tb" data-keep="tile ${key} ${size} ${['lists', 'library'].includes(key) ? st.page + st.list : ''}">${TILES[key][size ? 2 : 1]()}</div>${more.inner || ''}</section>`;
};
const box = (title, body, cls = '', style = '') => `<section class="tile ${cls}" style="${style}"><h1 class="th"><span>${title}</span></h1><div class="tb">${body}</div></section>`;
const BOARDS = {
  home: ['picks', 'keep', 'queue', 'releases', 'mixes', 'lyrics'],
  library: ['saved', 'playlists', 'history', 'artists', 'albums', 'pods'],
  explore: ['newest', 'genres', 'discover', 'trending'],
};
// Where a title on Lift's board leads. Without an entry, it's a plain heading.
const LIFTED = { picks: 'go:home', keep: 'go:home', releases: 'go:explore', queue: 'full:queue', saved: 'go:library', genres: 'go:explore', mixes: 'go:home', lyrics: 'full:lyrics', artists: 'go:library', albums: 'go:library', playlists: 'go:library', pods: 'go:library', trending: 'go:explore', discover: 'go:home' };
const LIFT = ['picks', 'keep', 'releases', 'queue', 'saved', 'genres', 'mixes', 'lyrics'];

// ---- Lift: the parts its versions share ----
// The overview shows each one open. Closed, they would all look like Dock.
const opened = key => st.view === 'all' ? LAYOUTS[key].open : st.lift;
const showing = key => opened(key) || st.was || LAYOUTS[key].open;
const lifter = (key, inner, cls = '', style = '', handle = '', label = 'Board') => `<div class="shade"></div><section class="lifter glass" aria-label="${label}" style="${style}" ${opened(key) ? '' : 'inert'}>${handle}<div class="inner ${cls}">${inner}</div></section>`;
const liftTiles = (keys, cls) => `<div class="tiles ${cls}" data-keep="lift ${cls}">${keys.map(key => tileOf(key, '', LIFTED[key] || '', 'back')).join('')}</div>`;
const boardButton = (to = 'board', on = !!st.lift) => ib(`lift:${on ? st.lift : to}`, on ? 'down' : 'board', on ? 'Close the board' : 'Open the board', 'glass round', 26, `aria-expanded="${on}"`);
const nothing = q => `<p class="none">Nothing matches “${esc(q)}”. Try a shorter word, like “moss”.</p>`;
const hunt = q => {
  const word = q.trim().toLowerCase();
  const has = (...texts) => texts.join(' ').toLowerCase().includes(word);
  const songs = SONGS.filter(s => has(s.title, s.artist)).sort((a, b) => has(b.title) - has(a.title)), by = new Set(songs.map(s => s.artist)), plays = x => ({ ...x, what: `play:${x.i}` });
  const Artists = ARTISTS.filter(a => by.has(a.title)).map(plays), Playlists = LISTS.filter(l => has(l.title)).map(l => ({ ...l, what: `list:${l.i2}` })), Albums = ALBUMS.filter(a => has(a.title, a.sub)).map(plays), Podcasts = PODS.filter(a => has(a.title)).map(plays);
  const more = [...Artists, ...Playlists, ...Albums, ...Podcasts];
  return { songs, more, kinds: { Artists, Playlists, Albums, Podcasts }, top: songs.length ? { ...songs[0], sub: songs[0].artist, what: `play:${songs[0].i}` } : more[0] };
};
const topHit = (top, liked) => `<section class="tile tophit" style="--c:${tint(top.i)}">${cv(top.i, 'bleed')}<div class="deck"><h1>${top.title}</h1><p>${top.sub || `${top.count} songs`}</p><div class="btns">${act(top.what, icon(top.count ? 'list' : 'play', 18) + (top.count ? 'Open' : 'Play'), 'cta')}${liked ? like(top.i) : ''}</div></div></section>`;
const kindOf = x => x.count ? `Playlist, ${x.count} songs` : x.round ? 'Artist' : x.sub;
const hitLines = items => `<div class="list">${items.map(x => act(x.what, cv(x.i, x.round ? 'round' : '') + words(x.title, kindOf(x)), 'line')).join('')}</div>`;
const matches = q => {
  if (!q.trim()) return '';
  const { songs, more, top } = hunt(q);
  if (!top) return nothing(q);
  return `<div class="tiles hits ${songs.length ? '' : 'nosongs'}">${topHit(top, songs.length)}${songs.length ? box('Songs', `<div class="list">${songs.map(s => row(s.i)).join('')}${songs.length < 7 ? `<h2 class="also">You might also like</h2>${SONGS.filter(s => !songs.includes(s)).slice(0, 9 - songs.length).map(s => row(s.i)).join('')}` : ''}</div>`) : ''}${more.length ? box('Artists, albums and playlists', hitLines(more)) : ''}</div>`;
};
const finder = (q, empty) => `<div class="findtop"><label class="field grow">${icon('search', 20)}<input type="search" data-find value="${esc(q)}" placeholder="Songs, artists, albums, playlists" aria-label="Search everything"></label><div class="chips" aria-label="Recent searches">${RECENT.map(text => act(`find:${text}`, text, '', '', `aria-pressed="${q === text}"`)).join('')}</div></div><div class="findbody">${matches(q) || empty}</div>`;
// Each tile, in order, takes the first free spot it fits in.
const pack = (tiles, cols) => {
  const taken = new Set();
  let rows = 1;
  const spots = tiles.map(([, shape]) => {
    const [high, wide] = SHAPES[shape];
    for (let at = 0; ; at++) {
      const r = at / cols | 0, c = at % cols, cells = [];
      for (let y = 0; y < high; y++) for (let x = 0; x < wide; x++) cells.push((r + y) * cols + c + x);
      if (c + wide > cols || cells.some(cell => taken.has(cell))) continue;
      cells.forEach(cell => taken.add(cell));
      rows = Math.max(rows, r + high);
      return `${r + 1}/${c + 1}/span ${high}/span ${wide}`;
    }
  });
  return { spots, rows };
};
const windowSize = () => document.getElementById('size').value.split('x').map(Number);
// The board is as tall as its rows. Past `most` rows it scrolls, and a strip of the next row shows there's more.
const fitting = rows => {
  const [w, h] = windowSize(), small = w <= 1000, most = small ? 2 : 3, more = rows > most ? 40 : 0;
  const room = h - (small ? 164 : 190), high = (room - 48 - (most - 1) * 12 - more) / most;
  return { cols: small ? 3 : 4, high, tall: more ? room : 48 + rows * high + (rows - 1) * 12 };
};
const cells = (rows, cols) => '<i></i>'.repeat(rows * cols);
const ownBoard = () => {
  const tiles = st.board, { cols } = fitting(1), { spots, rows } = pack(tiles, cols), { high, tall } = fitting(rows), edit = st.edit;
  const on = tiles.map(([key]) => key), off = Object.keys(TILES).filter(key => [...MINE.map(([k]) => k), ...SPARE].includes(key) && !on.includes(key));
  const changed = JSON.stringify(tiles) !== JSON.stringify(START);
  const tools = !edit ? `<span class="gap"></span>${act('edit', 'Edit', 'pill')}`
    : `<div class="chips" data-keep="tray" role="group" aria-label="Tiles to add">${off.map(key => act(`add:${key}`, icon('plus', 15) + TILES[key][0], 'withicon', '', `aria-label="Add ${TILES[key][0]}"`)).join('')}</div>${st.undo ? act('undo', 'Undo reset', 'pill') : changed ? act('reset', 'Reset', 'pill') : ''}${act('edit', 'Done', 'pill on')}`;
  const drawn = tiles.map(([key, shape], k) => tileOf(key, '', edit ? '' : { ...LIFTED, history: 'lift:recent' }[key] || '', 'back', {
    cls: `s-${shape}`, style: `grid-area:${spots[k]}`,
    attrs: edit ? `tabindex="0" role="group" aria-label="${TILES[key][0]}, ${shape}. Arrow keys move it, Shift and an arrow key resize it, Delete removes it."` : '',
    inner: edit ? `${ib(`remove:${key}`, 'min', `Remove ${TILES[key][0]}`, 'take', 14)}${act(`size:${key}`, svg('0 0 40 40', '<path d="M31 9v7a15 15 0 0 1-15 15H9" fill="none" stroke="currentColor" stroke-width="4.5" stroke-linecap="round"/>', 'aria-hidden="true"'), 'pull', `Resize ${TILES[key][0]}`)}` : '',
  })).join('');
  return { tall, body: `<header class="facehead"><h2>Your board</h2>${tools}</header>${tiles.length || edit ? `<div class="tiles mine slots ${edit ? 'editing' : ''}" data-keep="mine" style="--cols:${cols};--row:${high}px">${edit ? `<div class="cells">${cells(rows, cols)}</div>` : ''}${drawn}</div>` : '<p class="none">There are no tiles here yet. Press Edit to add some.</p>'}` };
};
const recentPanel = () => {
  const days = Object.entries(Object.groupBy(st.heard, x => x.day));
  return `<header class="facehead"><h2>Recently Played</h2></header>${days.length ? `<div class="days">${days.map(([day, songs]) => box(day, `<div class="list" data-keep="heard ${day}">${songs.map(({ i, at }) => `<div class="row">${act(`play:${i}`, cv(i) + words(SONGS[i].title, SONGS[i].artist), 'main')}<span class="ago">${at}</span>${ib(`forget:${i}`, 'close', `Remove ${SONGS[i].title} from Recently Played`, 'forget', 12)}</div>`).join('')}</div>`)).join('')}</div>` : '<p class="none">Nothing here yet. Songs show up after you play them.</p>'}`;
};
const songFace = () => `<div class="songface"><div class="deck"><div class="mast">${cv(st.now)}${name('big')}</div>${lyric()}${seek()}${transport(40)}</div>${drawing === 'merged' ? twoCards(true) : panel()}${ib('full', 'expand', 'Fill the window with the player', 'tofull', 17)}</div>`;
// Merged's search, as big as the board. It starts with your recent searches, like the app's.
const searchBody = () => {
  if (!st.find.trim()) return `<div class="tiles begin">${box('Recent searches', `<div class="list">${st.searches.map((text, k) => `<div class="row">${act(`again:${k}`, icon('recent', 19) + `<span>${esc(text)}</span>`, 'main')}${ib(`unfind:${k}`, 'close', `Remove “${text}” from recent searches`, '', 12)}</div>`).join('') || '<p class="hint">Your searches show up here.</p>'}</div>`)}${box('Browse', `<div class="browse">${GENRES.map(([text, color], k) => act(`genre:${k}`, `<b>${text}</b>${cv(k + 2)}`, '', '', `style="--c:${color}"`)).join('')}</div>`)}${box('Your playlists', crow(LISTS.slice(0, 8), l => `list:${l.i2}`))}${box('Artists you play', crow(ARTISTS))}</div>`;
  const { songs, kinds: by, top } = hunt(st.find);
  if (!top) return nothing(st.find);
  const has = [songs.length && 'Songs', ...Object.keys(by).filter(key => by[key].length)].filter(Boolean), only = has.includes(st.only) ? st.only : 'All';
  const others = [...by.Playlists, ...by.Albums, ...by.Podcasts], also = SONGS.filter(s => !songs.includes(s)).slice(0, 10 - songs.length);
  return `<div class="chips" role="group" aria-label="Show">${['All', ...has].map(key => act(`only:${key}`, key, '', '', `aria-pressed="${only === key}"`)).join('')}</div>${
    only === 'Songs' ? box('Songs', `<div class="list"><div class="rows2">${songs.map(s => row(s.i)).join('')}</div></div>`, 'whole')
    : only !== 'All' ? box(only, `<div class="list"><div class="grid big">${by[only].map(x => square2(x, x.what)).join('')}</div></div>`, 'whole')
    : `<div class="tiles found">${topHit(top, songs.length)}${box(songs.length ? 'Songs' : 'You might also like', `<div class="list">${songs.map(s => row(s.i)).join('')}${songs.length && also.length ? '<h2 class="also">You might also like</h2>' : ''}${also.map(s => row(s.i)).join('')}</div>`)}${by.Artists.length + others.length ? `<div class="stack">${by.Artists.length ? box('Artists', crow(by.Artists.slice(0, 3)), others.length ? 'short' : '') : ''}${others.length ? box('More results', hitLines(others)) : ''}</div>` : ''}</div>`}`;
};
// It covers the tabs and recent songs, so the dock keeps its width.
const dockFind = ([, text, glyph]) => `<div class="dockfind">${act('shut', icon(glyph, 24) + `<span>${text}</span>`, 'tab', `Back to ${text}`)}<label class="field grow">${icon('search', 20)}<input type="search" data-find value="${esc(st.find)}" placeholder="Songs, artists, albums, playlists" aria-label="Search everything"></label></div>`;
const EMPTY = { find: () => liftTiles(LIFT, 'b-lift'), parts: () => liftTiles(['genres', 'history', 'artists'], 'b-part') };

// ---- The layouts ----
const LAYOUTS = {
  merged: {
    name: 'Merged', open: 'search', like: 'parts',
    idea: 'Search opens inside the dock, with its results in a big panel above. The board is just as big, and you can edit it. Now Playing opens with Up Next, and Lyrics and Comments fold away above it. At full size, both cards are open.',
    from: 'Parts, Yours and Steps’ search. Recent songs come from the app’s play history.',
    good: 'Tabs only change the page. The filters for Home, Library and Explore are all beside the title.',
    limit: 'Playlists are no longer always in view. They’re in Library, search and the board. While you search, the field covers the tabs and recent songs.',
    draw() {
      const at = showing('merged'), find = opened('merged') === 'search';
      const { tall, body } = { board: ownBoard, recent: () => ({ tall: 330, body: recentPanel() }), song: () => ({ tall: 400, body: songFace() }), search: () => ({ tall: 2000, body: `<div class="findbody">${searchBody()}</div>` }) }[at]();
      return `${topbar()}${scroller(content(dockHome))}${lifter('merged', body, `${['board', 'search'].includes(at) ? '' : 'facet'} f-${at}`, `--tall:${tall}px`, '', { board: 'Your board', recent: 'Recently played', song: 'Player', search: 'Search results' }[at])}
        ${dockbar({ first: boardButton('board', st.lift === 'board'), player: 'lift:song', next: true, recents: true, last: ib('lift:search', find ? 'close' : 'search', find ? 'Close search' : 'Search', 'glass round', find ? 20 : 26, `aria-expanded="${find}"`) })}${st.full ? full() : ''}`;
    },
  },
  steps: {
    name: 'Steps', open: 'half',
    idea: 'The board opens halfway first, so you can keep using the page above it. Drag the handle, click it or scroll on it to change the height. L goes one step further each time.',
    from: 'iPhone sheets like the one in Maps, which stop at several heights.',
    good: 'It fixes Lift’s biggest limit: you can use the page and your favorite tiles together.',
    limit: 'The top row has to hold the tiles you use most. In a small window, half open leaves a short page.',
    draw() {
      const big = showing('steps') === 'board';
      return `${topbar()}${scroller(content(dockHome))}${lifter('steps', liftTiles(['keep', 'queue', 'lyrics', 'saved', 'picks', 'releases', 'genres', 'mixes'], 'b-steps'), '', '', `<button class="grab" data-do="lift:${big ? 'half' : 'board'}" aria-label="${big ? 'Make the board smaller' : 'Make the board bigger'}"><i></i></button>`)}
        ${dockbar({ first: boardButton('half') })}${st.full ? full() : ''}`;
    },
  },
  parts: {
    name: 'Parts', open: 'song',
    idea: 'Each part of the dock grows into its own panel. Press the song, All, Search or the current tab again. The Board button still opens everything.',
    from: 'Lift, mixed with the way Dynamic Island grows on an iPhone.',
    good: 'You open only what you need, and most of the page stays visible. One panel turns into the next.',
    limit: 'You have to learn that pressing a tab again opens more. The small arrow is the only hint.',
    draw() {
      const at = showing('parts');
      const [tall, body] = {
        home: [270, () => liftTiles(['keep', 'picks', 'mixes'], 'b-part')],
        library: [250, () => liftTiles(['saved', 'artists', 'albums'], 'b-part')],
        explore: [250, () => liftTiles(['releases', 'genres'], 'b-part')],
        playlists: [204, () => `<header class="facehead"><h2>Playlists</h2>${act(no('New Playlist'), icon('plus', 16) + 'New Playlist', 'pill')}</header><div class="tiles every8">${crow(LISTS, l => `list:${l.i2}`)}</div>`],
        song: [336, songFace],
        search: [400, () => finder(st.find, EMPTY.parts())],
        board: [0, () => liftTiles(LIFT, 'b-lift')],
      }[at];
      const find = st.lift === 'search';
      return `${topbar()}${scroller(content(dockHome))}${lifter('parts', body(), tall ? `facet f-${at}` : '', `--tall:${tall}px`)}
        ${dockbar({ first: boardButton('board', st.lift === 'board'), player: 'lift:song', others: 'lift:playlists', again: true, last: ib('lift:search', find ? 'close' : 'search', find ? 'Close search' : 'Search', 'glass round', find ? 20 : 26, `aria-expanded="${find}"`) })}${st.full ? full() : ''}`;
    },
  },
  now: {
    name: 'Now', open: 'board',
    idea: 'The player and the board become one. Press the song or the Board button, and the small cover grows into artwork on glass colored by the song, with your tiles beside it.',
    from: 'WoofMusic’s full player and Lift’s board, joined so there’s only one big view.',
    good: 'It’s the prettiest, and you don’t have to choose between the player and the board. The dock shows what’s next.',
    limit: 'It has six tiles instead of eight, because the player takes a third of the board.',
    draw() {
      return `${topbar()}${scroller(content(dockHome))}${lifter('now', `<section class="nowplay" aria-label="Now playing">${cv(st.now, 'bigart')}<div class="deck">${name('big')}${lyric()}${seek()}${transport(46)}</div></section>${liftTiles(['lyrics', 'queue', 'picks', 'saved', 'mixes', 'releases'], 'b-now')}`, 'split')}
        ${dockbar({ first: boardButton(), player: 'lift', next: true })}${st.full ? full() : ''}`;
    },
  },
  find: {
    name: 'Find', open: 'board',
    idea: 'Search and the board become one. Press Search or just start typing on any page. Your tiles turn into results as you type.',
    from: 'Lift, mixed with Spotlight on a Mac and the App Library on an iPhone.',
    good: 'It’s the fastest for a big library, and the dock needs one round button instead of two.',
    limit: 'Anyone who only wants the board also sees the search field. Letter keys start a search, so they can’t be shortcuts.',
    draw() {
      const open = !!st.lift;
      return `${topbar()}${scroller(content(dockHome))}${lifter('find', finder(st.view === 'all' ? 'moss' : st.find, EMPTY.find()))}
        ${dockbar({ last: ib('lift', open ? 'close' : 'search', open ? 'Close search' : 'Search and board', 'glass round', open ? 20 : 26, `aria-expanded="${open}"`) })}${st.full ? full() : ''}`;
    },
  },
  yours: {
    name: 'Yours', open: 'board',
    idea: 'You build the board yourself. Press Edit to drag tiles, choose one of four shapes, remove tiles or add new ones.',
    from: 'Lift, mixed with editing widgets on an iPhone’s Home Screen.',
    good: 'Everyone gets the board they want, including tiles Lift has no room for, like Artists and Podcasts.',
    limit: 'Every tile has to look good in four shapes, so it’s the most work to build. A full board has to scroll.',
    draw() {
      const edit = st.edit || st.view === 'all';
      const on = st.mine.map(([key]) => key), off = [...MINE.map(([key]) => key), ...SPARE].filter(key => !on.includes(key));
      const tileAt = ([key, shape]) => tileOf(key, '', edit ? '' : LIFTED[key] || '', 'back', {
        cls: `s-${shape}`, style: `grid-area:span ${SHAPES[shape][0]}/span ${SHAPES[shape][1]}`,
        attrs: edit ? `tabindex="0" aria-label="${TILES[key][0]}. Use the left and right arrow keys to move it."` : '',
        inner: edit ? `${ib(`remove:${key}`, 'min', `Remove ${TILES[key][0]}`, 'take', 14)}<div class="shapes">${Object.keys(SHAPES).map(to => ib(`shape:${key}:${to}`, to, `${to[0].toUpperCase()}${to.slice(1)}`, '', 18, `aria-pressed="${to === shape}"`)).join('')}</div>` : '',
      });
      return `${topbar()}${scroller(content(dockHome))}${lifter('yours', `<header class="facehead"><h2>Your board</h2>${edit ? `<div class="chips" aria-label="Tiles to add">${off.map(key => act(`add:${key}`, icon('plus', 15) + TILES[key][0], 'withicon')).join('')}</div>${act('reset', 'Reset', 'pill')}${act('edit', 'Done', 'pill on')}` : `<span class="gap"></span>${act('edit', 'Edit', 'pill')}`}</header>${on.length ? `<div class="tiles mine ${edit ? 'editing' : ''}" data-keep="mine">${st.mine.map(tileAt).join('')}</div>` : `<p class="none">Your board is empty. ${edit ? 'Add a tile above.' : 'Press Edit to add tiles.'}</p>`}`)}
        ${dockbar({ first: boardButton() })}${st.full ? full() : ''}`;
    },
  },
  boards: {
    name: 'Boards',
    idea: 'Each tab is its own board. Home, Library and Explore slide sideways, like Home Screen pages. Click a tile’s title to open it above the dock.',
    from: 'Dock’s bar stays the same. Each scrolling page becomes a board like Board’s.',
    good: 'It keeps your phone’s three tabs, and each one shows everything at once. From the default size up, no tile hides behind the dock.',
    limit: 'You see one board at a time, so Library is one click from Home. Small windows have to scroll.',
    draw() {
      const board = BOARDS[st.page];
      return `${topbar()}<div class="pagebox vt-page">${st.search || st.q || !board ? scroller(content(() => '')) : st.tile ? `<div class="grown">${tileOf(st.tile, 'large')}</div>` : `<div class="tiles b-${st.page}" data-keep="board ${st.page}">${board.map(key => tileOf(key)).join('')}</div>`}</div>${dockbar()}${st.full ? full() : ''}`;
    },
  },
  lift: {
    name: 'Lift', open: 'board',
    idea: 'Pages work like they do on your phone. Press the Board button (or L), and the dock grows into a board over any page. Press it again to shrink it back.',
    from: 'Dock’s pages and bar. Board’s tiles live inside the bar until you need them.',
    good: 'It’s the closest to your phone. Every part of the app is one click away from any page, and you keep your place.',
    limit: 'The board stays hidden until you open it, then it covers the page.',
    draw() {
      return `${topbar()}${scroller(content(dockHome))}${lifter('lift', liftTiles(LIFT, 'b-lift'))}${dockbar({ first: boardButton() })}${st.full ? full() : ''}`;
    },
  },
  swap: {
    name: 'Swap',
    idea: 'One big pane has six live tiles beside it. Click a tile’s title or a dock tab, and it swaps places with the big pane.',
    from: 'Board’s enlarged tile. Its strip of plain buttons becomes working tiles, with Dock’s bar below.',
    good: 'You can browse while Up Next, lyrics and new releases stay beside you and keep working.',
    limit: 'The page gets a bit more than half the width. Tiles move when they swap, so their places aren’t fixed.',
    draw() {
      const [main, ...rest] = st.slots;
      const big = st.search || st.q ? `<section class="tile large"><h1 class="th">Search</h1><div class="tb">${results()}</div></section>` : tileOf(main, 'large', '');
      return `<div class="pair">${big}<div class="beside"><header>${corner()}</header><div class="six" data-keep="six">${rest.map(key => tileOf(key, '', `swap:${key}`)).join('')}</div></div></div>${dockbar()}${st.full ? full() : ''}`;
    },
  },
  dock: {
    name: 'Dock',
    idea: 'Everything you reach for sits in one floating bar at the bottom. The page gets the whole window.',
    from: 'WoofMusic’s tab bar, mini player and search button, joined by your playlists.',
    good: 'It feels most like your phone app and has the biggest page.',
    limit: 'The bar floats over the bottom of the page. Smaller windows show fewer playlists; the +2 or +5 button opens the rest.',
    draw() {
      return `${topbar()}${scroller(content(dockHome))}${dockbar()}${st.full ? full() : ''}`;
    },
  },
  stage: {
    name: 'Stage',
    idea: 'The player runs across the top and music to browse is below. As you scroll, the player shrinks to a thin bar. It can also fill the window.',
    from: 'WoofPlay’s video page: the video on top, its buttons and comments, then what’s next.',
    good: 'You see the song, lyrics and queue together with the page.',
    limit: 'Until you scroll, the player takes almost half the window’s height. A small window shows the lyrics and queue only when the player fills it.',
    draw() {
      const home = () => moods() + part('New Releases <b class="badge">3 new</b>', freshBody()) + part('Quick Picks', picks(12)) + `<div class="duo">${keep()}<section class="card"><h2>Your Mixes</h2>${mixes()}</section></div>` + part('Daily Discover', discover());
      return `<section class="stage ${st.stage} vt-stage">${cv(st.now, 'art')}${corner()}
          <div class="mid">${name('big')}<div class="acts"><span class="votes">${act(`like:${st.now}`, icon('thumb', 20) + '1.2K', '', 'Like', `aria-pressed="${st.liked.has(st.now)}"`)}${act(no('Dislike'), icon('thumb', 20, 'turned'), '', 'Dislike')}</span>${ib(no('Sharing'), 'share', 'Share', 'fill')}${ib(no('Add to playlist'), 'plus', 'Add to playlist', 'fill')}${ib(no('Downloading'), 'save', 'Download', 'fill')}</div>${lyric()}${seek()}${transport(40)}</div>
          ${panel('onstage')}
          <div class="sizes">${ib('stage:fill', 'expand', 'Fill the window with the player', 'grow', 18)}${ib('stage:slim', 'up', 'Shrink the player to a bar', 'up', 18)}${ib('stage:open', 'down', 'Back to the normal player', 'down', 18)}</div>
        </section>
        ${st.stage === 'fill' ? '' : `<nav class="under" aria-label="Main">${seg('go', PAGES, here())}<div class="pinrow" data-keep="pins">${LISTS.map((l, k) => act(`list:${k}`, cv(l.i) + `<span>${l.title}</span>`, '', '', st.page === 'list' && st.list === k ? 'aria-current="page"' : '')).join('')}</div>${field()}</nav>${scroller(content(home), 'feed')}`}`;
    },
  },
  columns: {
    name: 'Columns',
    idea: 'You move from left to right: choose a place, choose something in it, then see its songs. The player is in the toolbar.',
    from: 'Today’s library sidebar and WoofMusic’s wide layouts, rebuilt for mouse and keyboard.',
    good: 'It’s fastest with a big library, and you always see where you are. The up and down arrow keys move through a list.',
    limit: 'Covers are smaller, so it feels less playful and less like your phone apps.',
    draw() {
      const PLACES = [['home', 'Home', 'home'], ['explore', 'Explore', 'explore'], ['playlists', 'Playlists', 'list'], ['albums', 'Albums', 'album'], ['artists', 'Artists', 'person'], ['podcasts', 'Podcasts', 'mic']];
      const simple = entries => entries.map(([text, glyph]) => ({ text, sub: '', art: `<i class="cv plain">${icon(glyph, 20)}</i>` }));
      const covers = items => items.map(x => ({ text: x.title, sub: x.sub || `${x.count} songs`, art: cv(x.i, x.round ? 'round' : '') }));
      const entries = {
        home: () => simple([['Keep Listening', 'recent'], ['Quick Picks', 'wave'], ['Your Mixes', 'shuffle'], ['Daily Discover', 'album'], ['New Releases', 'bell']]),
        explore: () => simple([['New albums & singles', 'album'], ['Moods & genres', 'explore'], ['Trending', 'wave']]),
        playlists: () => [...SPECIAL.map(([glyph, text, sub]) => ({ text, sub, art: `<i class="cv sticker">${cut(glyph, 36)}</i>` })), ...covers(LISTS)],
        albums: () => covers(ALBUMS), artists: () => covers(ARTISTS), podcasts: () => covers(PODS),
      }[st.place]();
      const on = Math.min(st.entry[st.place], entries.length - 1);
      const table = (x, by) => { const rows = songsOf(by); return `<div class="hero small">${x.art}<div><h2>${x.text}</h2><p>${x.sub}</p><div class="btns">${act(`play:${rows[0].i}`, icon('play', 18) + 'Play', 'cta')}${ib(`play:${rows[4].i}`, 'shuffle', 'Shuffle', 'fill')}${ib(no('Downloading'), 'save', 'Download', 'fill')}${ib(no('The menu'), 'more', 'More', 'fill')}</div></div></div><div class="rows table">${rows.map(s => row(s.i)).join('')}</div>`; };
      const detail = () => st.q ? results() : st.place === 'home' ? part(entries[on].text, [() => `<div class="keeping">${keepBody()}</div>`, () => moods() + picks(12), mixes, discover, freshBody][on]())
        : st.place === 'explore' ? part(entries[on].text, [freshBody, genres, () => `<div class="rows">${turn(SONGS, 2).slice(0, 9).map(s => row(s.i)).join('')}</div>`][on]()) : table(entries[on], on + PLACES.findIndex(p => p[0] === st.place));
      const sideBtn = (key, glyph, text) => ib(`side:${key}`, glyph, text, '', 20, `aria-pressed="${st.side === key}"`);
      return `<header class="tool">${transport(26)}<div class="display">${act('full', cv(st.now, 'vt-cover'), '', 'Open the player')}<div>${words(song().title, song().artist)}${range()}</div>${like(st.now)}</div><div class="cluster">${sideBtn('lyrics', 'quote', 'Lyrics')}${sideBtn('queue', 'list', 'Up Next')}${sideBtn('comments', 'text', 'Comments')}</div>${field()}${corner()}</header>
        <div class="cols ${st.side ? 'withside' : ''}">
          <nav class="col places" aria-label="Places" data-keep="places">${PLACES.map(([key, text, glyph], k) => (k === 2 ? '<h3>Library</h3>' : '') + act(`place:${key}`, icon(glyph, 20) + `<span>${text}</span>`, 'line', '', st.place === key ? 'aria-current="page"' : '')).join('')}${act(no('New Playlist'), icon('plus', 20) + '<span>New Playlist</span>', 'line')}</nav>
          <nav class="col" aria-label="${st.place}" data-keep="col ${st.place}">${entries.map((x, k) => act(`entry:${k}`, x.art + (x.sub ? words(x.text, x.sub) : `<span>${x.text}</span>`), 'line', '', on === k && !st.q ? 'aria-current="page"' : '')).join('')}</nav>
          <div class="col detail" data-keep="detail ${st.place} ${on} ${!!st.q}">${detail()}</div>
          ${st.side ? `<aside class="col side"><h3>${PANELS.find(p => p[0] === st.side)[1]}${ib(`side:${st.side}`, 'close', 'Close this column', '', 14)}</h3>${panelBody(st.side)}</aside>` : ''}
        </div>${st.full ? full() : ''}`;
    },
  },
  board: {
    name: 'Board',
    idea: 'Home is one board of tiles, with no page to scroll. Click a tile’s title to make it bigger. The other tiles move to a strip on the right.',
    from: 'WoofPlay’s Keep Watching and New Videos cards. Here, every part of the app is a card.',
    good: 'You see your song, lyrics, queue, picks and playlists at once, with no menus.',
    limit: 'It’s the busiest and the most work to build. A small window has to hide some tiles.',
    draw() {
      const T = ['np', 'picks', 'keep', 'queue', 'lists', 'lyrics', 'saved', 'fresh', 'explore'];
      const big = st.search || st.q ? '' : st.tile;
      const chip = key => act(`tile:${key}`, TILES[key][3]() + `<span>${TILES[key][0]}</span>`, 'chip', '', `style="--vt:t-${key}"`);
      const rest = T.filter(key => key !== big);
      return `<header class="bar">${act('tile:', icon('board', 20) + '<span>Board</span>', 'homebtn', '', big || st.q ? '' : 'aria-current="page"')}${field('grow')}${corner()}</header>
        ${st.q ? scroller(results()) : big ? `<div class="focus">${tileOf(big, 'large')}<nav class="rail" aria-label="Other tiles">${rest.map(chip).join('')}${big === 'np' ? '' : `<div class="railplay">${transport(24)}</div>`}</nav></div>` : `<div class="board">${T.map(key => tileOf(key)).join('')}</div>`}`;
    },
  },
  room: {
    name: 'Room',
    idea: 'The player is the whole window. Pages slide over it on a sheet of glass, and your playlists peek up from the bottom like records.',
    from: 'WoofMusic’s full player, with its Up Next card grown into a sheet for every page.',
    good: 'It’s the best looking, and large lyrics and artwork always come first.',
    limit: 'You browse in about two thirds of the window, so it’s weaker for long searches.',
    draw() {
      const home = () => moods() + part('Quick Picks', picks(8)) + keep() + part('New Releases', freshBody()) + part('Your Mixes', mixes());
      const open = st.sheet || st.search || st.q;
      return `${cv(st.now, 'wall vt-cover')}<header class="bar">${seg('go', [['listen', 'Listen', 'quote'], ...PAGES], open ? here() : 'listen', 'glass nav')}${ib('search', 'search', 'Search', 'glass round', 20, `aria-pressed="${!!st.search}"`)}<span class="gap"></span>${corner()}</header>
        ${open ? `<section class="sheet glass vt-sheet"><header>${back()}<h1>${title()}</h1>${st.search ? field('grow') : '<span class="gap"></span>'}${ib('go:listen', 'close', 'Close this sheet', 'fill', 14)}</header>${scroller(content(home))}</section>
          <div class="minip glass vt-deck">${act('go:listen', cv(st.now) + words(song().title, song().artist), 'main', 'Back to the player')}${ib('prev', 'next', 'Previous', 'flipped', 20)}${playing(24)}${ib('next', 'next', 'Next', '', 20)}<u data-fill></u></div>`
    : `<div class="listen">${panel('bare')}<div class="deck vt-deck">${name('big')}${seek()}${transport(46)}</div></div>`}
        <nav class="sleeves" aria-label="Playlists">${LISTS.map((l, k) => act(`list:${k}`, cv(l.i) + `<span>${l.title}</span>`, '', '', open && st.page === 'list' && st.list === k ? 'aria-current="page"' : '')).join('')}</nav>`;
    },
  },
};
const TAG = { merged: '6', steps: '1', parts: '2', now: '3', find: '4', yours: '5', boards: 'A', lift: 'B', swap: 'C', dock: '', stage: '', columns: '', board: '', room: '' };
const GROUPS = { merged: 'Parts and Yours together', steps: 'Five ways to extend Lift', boards: 'Dock and Board combined', dock: 'The first five' };
const KEYS = Object.keys(TAG), titled = key => `${TAG[key]}${TAG[key] && ' '}${LAYOUTS[key].name}`;
if (KEYS.includes(asked)) st.view = asked;

// ---- What each click does ----
const calm = { search: false, q: '', full: false, pop: '', sheet: true, lift: '', edit: false, undo: null, special: undefined };
// Changing songs moves the old one to the front of the recent songs.
const change = i => {
  if (i !== st.now) st.heard = [{ i: st.now, day: 'Today', at: 'Just now' }, ...st.heard.filter(x => x.i !== i && x.i !== st.now)];
  Object.assign(st, { now: i, t: 0 });
};
const tilesHere = () => st[st.view === 'merged' ? 'board' : 'mine'];
const setTiles = tiles => { st[st.view === 'merged' ? 'board' : 'mine'] = tiles; st.undo = null; };
const DO = {
  genre: v => { if (st.lift) Object.assign(st, calm, { page: 'explore', genre: +v }); else st.genre = st.genre === +v ? -1 : +v; },
  again: k => { st.find = st.searches[k]; },
  unfind: k => { st.searches = st.searches.filter((_, x) => x !== +k); },
  only: v => { st.only = v; },
  view: v => { Object.assign(st, { view: v, full: false, pop: '', search: false, q: '', tile: '', sheet: false, stage: 'open', page: 'home', lift: '', was: '', find: '', genre: -1, edit: false, undo: null, slots: ['home', 'queue', 'library', 'releases', 'lyrics', 'keep', 'explore'], special: undefined }); history.replaceState(null, '', v === 'all' ? location.pathname : `#${v}`); },
  go: v => v === 'listen' ? Object.assign(st, { ...calm, sheet: false, page: 'home' }) : st.view === 'swap' ? DO.swap(v) : Object.assign(st, calm, { page: v, tile: '' }),
  all: () => { DO.go('library'); st.kind = 'Playlists'; if (st.view === 'boards') st.tile = 'playlists'; },
  // The clicked tile and the big pane trade places.
  swap: v => { st.raised = v; const k = st.slots.indexOf(v); if (k > 0) [st.slots[0], st.slots[k]] = [v, st.slots[0]]; Object.assign(st, calm, { page: PAGES.some(p => p[0] === v) ? v : 'home' }); },
  lift: to => { to ||= 'board'; st.lift = st.lift === to ? '' : to; if (st.lift === 'song') st.peek = false; Object.assign(st, { pop: '', find: '', only: 'All', edit: false, undo: null }); },
  find: v => { st.find = v; },
  shut: () => DO.lift(st.lift),
  edit: () => { st.edit = !st.edit; st.undo = null; },
  shape: (key, to) => setTiles(tilesHere().map(x => x[0] === key ? [key, to] : x)),
  size: key => { const order = Object.keys(SHAPES), now = tilesHere().find(x => x[0] === key)[1]; DO.shape(key, order[(order.indexOf(now) + 1) % order.length]); },
  remove: key => setTiles(tilesHere().filter(x => x[0] !== key)),
  add: key => setTiles([...tilesHere(), [key, 'small']]),
  reset: () => { const old = tilesHere(); setTiles(st.view === 'merged' ? START : MINE); if (st.view === 'merged') st.undo = old; },
  undo: () => setTiles(st.undo),
  forget: i => { st.heard = st.heard.filter(x => x.i !== +i); },
  list: (v, special) => { if (st.view === 'swap') DO.swap('library'); if (st.page !== 'list') st.from = st.page; Object.assign(st, calm, { list: +v, page: 'list', special: special === undefined ? undefined : +special }); if (st.view === 'board') st.tile = 'lists'; },
  back: () => Object.assign(st, calm, { page: ['board', 'swap'].includes(st.view) ? 'library' : st.from }),
  play: v => { change(+v); Object.assign(st, { on: true, pop: '' }); },
  toggle: () => { st.on = !st.on; },
  next: () => change((st.now + 1) % SONGS.length),
  prev: () => change(st.t > 3 ? st.now : (st.now + SONGS.length - 1) % SONGS.length),
  like: v => { if (!st.liked.delete(+v)) st.liked.add(+v); },
  seek: v => { st.t = +v; },
  speed: () => { st.speed = { 1: 1.25, 1.25: 1.5, 1.5: 1 }[st.speed]; },
  panel: v => {
    // In Merged's now playing panel, pressing the open tab again folds its card.
    if (st.view === 'merged' && !st.full) st.peek = !st.peek || v !== (st.panel === 'comments' ? 'comments' : 'lyrics');
    st.panel = v;
  },
  peek: () => { st.peek = false; },
  full: which => { st.full = !st.full; st.pop = ''; if (which) st.panel = which; },
  search: () => { st.search = !st.search; st.q = ''; st.pop = ''; st.lift = ''; },
  pop: v => { st.pop = st.pop === v ? '' : v; },
  mood: v => { st.mood = st.mood === +v ? -1 : +v; },
  kind: v => { st.kind = v; },
  place: v => { st.place = v; st.q = ''; },
  entry: v => { st.entry[st.place] = +v; st.q = ''; },
  side: v => { st.side = st.side === v ? '' : v; },
  tile: v => { Object.assign(st, { raised: v || st.tile, tile: v, q: '', pop: '', special: undefined }); if (st.view === 'board') st.page = v === 'lists' ? 'library' : 'home'; },
  stage: v => { st.stage = v; st.stageAt = Date.now(); },
  toast: v => { st.toast = v; clearTimeout(st.timer); st.timer = setTimeout(() => { st.toast = ''; all('.toast').forEach(x => x.remove()); }, 2600); },
};
const MOVES = new Set(['go', 'list', 'back', 'full', 'search', 'tile', 'stage', 'swap', 'all']);

// ---- Drawing ----
// `st.hold` keeps the old shape for one drawing, so the CSS has something to animate from.
const win = key => { drawing = key; const at = LAYOUTS[key].open ? st.hold ?? opened(key) : ''; return `<div class="win w-${key} ${LAYOUTS[key].like ? `w-${LAYOUTS[key].like}` : ''} ${LAYOUTS[key].open ? 'uplift' : ''} ${at ? 'lifted' : ''}" data-lift="${at}" style="--c:${tint(st.now)}">${LAYOUTS[key].draw()}${pop()}${st.toast ? `<p class="toast glass" role="status">${st.toast}</p>` : ''}</div>`; };
const notes = key => { const l = LAYOUTS[key]; return `<dl class="notes"><div><dt>Idea</dt><dd>${l.idea}</dd></div><div><dt>Comes from</dt><dd>${l.from}</dd></div><div><dt>Good</dt><dd>${l.good}</dd></div><div><dt>Limit</dt><dd>${l.limit}</dd></div></dl>`; };
const still = matchMedia('(prefers-reduced-motion: reduce)');
const solo = (s = '') => document.querySelector(`.solo .win ${s}`);
const zoomed = () => +solo()?.style.zoom || 1;
const SPRING = 'cubic-bezier(.16,1,.3,1)';
const between = (a, b) => `translate(${(a.left - b.left) / zoomed()}px,${(a.top - b.top) / zoomed()}px) scale(${a.width / b.width},${a.height / b.height})`;
// Recent songs: where each cover is now, including the one that's playing.
const shelf = () => {
  if (!solo('.heard') || st.full) return null;
  const playing = st.lift === 'song' && solo('.mast .cv') || solo('.minip .main .cv'), spots = {};
  [...all('.solo .heard [data-song]').map(e => [e.dataset.song, e]), [solo('.minip').dataset.now, playing]].forEach(([i, e]) => { const r = e.getBoundingClientRect(); if (r.width) spots[i] = { e, r }; });
  return { spots, songs: [st.view, solo('.minip').dataset.now, ...all('.solo .heard [data-song]').map(e => e.dataset.song)].join(), size: solo().style.width };
};
// A copy of a cover, placed over `home` exactly where the cover is now.
const float = (e, r, home) => {
  const box = home.getBoundingClientRect(), z = zoomed(), copy = home.appendChild((e.matches('.cv') ? e : e.querySelector('.cv')).cloneNode(true));
  copy.className = 'cv leaving';
  Object.assign(copy.style, { left: `${(r.left - box.left) / z}px`, top: `${(r.top - box.top) / z}px`, width: `${r.width / z}px`, height: `${r.height / z}px` });
  return (frames, timing) => copy.animate(frames, timing).finished.then(() => copy.remove(), () => copy.remove());
};
// After a song change, covers slide between the recent songs and the player.
const slide = before => {
  const after = before && !still.matches && shelf();
  if (!after || before.songs === after.songs || before.size !== after.size || before.songs.split(',')[0] !== st.view) return;
  Object.entries(after.spots).forEach(([i, { e, r }]) => {
    const old = before.spots[i]?.r, lifted = old && Math.abs(old.width - r.width) > 1;
    if (!old) e.animate([{ opacity: 0, scale: .7 }, {}], { duration: 300, easing: 'ease-out' });
    else if (Math.hypot(old.left - r.left, old.top - r.top) > 1) e.animate([{ transformOrigin: '0 0', zIndex: lifted ? 4 : 2, transform: between(old, r) }, { transformOrigin: '0 0', zIndex: lifted ? 4 : 2, transform: 'none' }], { duration: 480, easing: SPRING });
  });
  // The oldest cover has no place left, so it shrinks away.
  Object.entries(before.spots).filter(([i]) => !after.spots[i]).forEach(([, { e, r }]) => float(e, r, solo('.dockrow'))([{}, { opacity: 0, scale: .5 }], { duration: 220, easing: 'ease-out' }));
  if (before.songs.split(',')[1] !== after.songs.split(',')[1]) all('.solo .minip .main .words, .solo .mast .words').forEach(e => e.animate([{ opacity: 0, translate: '8px' }, {}], { duration: 320, easing: SPRING }));
};
const paint = () => {
  const spots = Object.fromEntries(all('[data-keep]').map(e => [e.dataset.keep, [e.scrollTop, e.scrollLeft]]));
  const focused = document.activeElement?.dataset?.do, onHandle = document.activeElement?.matches('.grab');
  const zone = ['.dockrow', '.lifter'].find(x => document.activeElement?.closest(x)), before = shelf();
  out.className = st.view === 'all' ? 'every' : 'solo';
  out.innerHTML = st.view === 'all'
    ? KEYS.map(key => `${GROUPS[key] ? `<h2>${GROUPS[key]}</h2>` : ''}<article><div class="fit"><div inert>${win(key)}</div></div><button class="open" data-do="view:${key}"><b>${titled(key)}</b><span>${LAYOUTS[key].idea}</span></button></article>`).join('')
    : `<div class="fit">${win(st.view)}</div>${notes(st.view)}`;
  // Nothing behind the full player can be clicked or focused.
  if (solo('.full')) all('.solo .win > :not(.full, .toast)').forEach(e => { e.inert = true; });
  all('#views button').forEach(b => b.setAttribute('aria-pressed', b.dataset.do === `view:${st.view}`));
  all('[data-keep]').forEach(e => { const at = spots[e.dataset.keep]; if (at) [e.scrollTop, e.scrollLeft] = at; });
  const again = focused && all('[data-do]').filter(e => e.dataset.do === focused && !e.closest('[inert]'));
  if (focused) (onHandle ? all('.grab')[0] : again.find(e => zone && e.closest(zone)) || (zone === '.dockrow' ? solo('.minip .main') : again[0]))?.focus({ preventScroll: true });
  sized();
  tick(true);
  slide(before);
};
const edgesNow = () => {
  const outer = solo().getBoundingClientRect(), glass = solo('.lifter').getBoundingClientRect(), z = zoomed();
  return [glass.top - outer.top, outer.right - glass.right, outer.bottom - glass.bottom, glass.left - outer.left].map(v => `${v / z}px`).join(' ');
};
const holdAt = edges => { const board = solo('.lifter'); Object.assign(board.style, { transition: 'none', inset: edges }); board.getBoundingClientRect(); board.style.transition = ''; return board; };
// Moving an element resets its scrolling. This remembers it, and returns a function that puts it back.
const scrolls = root => {
  const kept = all('*', root).filter(e => e.scrollTop || e.scrollLeft).map(e => [e, e.scrollTop, e.scrollLeft]);
  return () => kept.forEach(([e, top, left]) => { e.scrollTop = top; e.scrollLeft = left; });
};
// Merged's parts from left to right. A panel comes in from its part's side, and the old one leaves the other way.
const PARTS = ['board', 'recent', 'song', 'search'];
// Lift's glass goes from the shape it has right now, even halfway through an animation, to its next one.
const raise = () => {
  const from = solo().dataset.lift, edges = edgesNow(), leaving = solo('.inner');
  const scrollBack = scrolls(leaving), box = { width: `${leaving.offsetWidth}px`, height: `${leaving.offsetHeight}px` };
  if (from) st.was = from;
  st.hold = from;
  paint();
  delete st.hold;
  const board = holdAt(edges), inner = solo('.inner'), moved = from && st.lift && from !== st.lift && st.view !== 'steps';
  solo().classList.toggle('lifted', !!st.lift);
  solo().dataset.lift = st.lift;
  board.style.inset = '';
  if (st.lift) st.was = st.lift;
  if (still.matches) return;
  if (moved && st.view === 'merged') {
    const side = Math.sign(PARTS.indexOf(st.lift) - PARTS.indexOf(from)) * 56;
    all('[data-keep]', leaving).forEach(e => e.removeAttribute('data-keep'));
    leaving.classList.add('ghost');
    leaving.inert = true;
    Object.assign(leaving.style, box);
    board.append(leaving);
    scrollBack();
    leaving.animate([{ opacity: 1, translate: '-50%' }, { opacity: 0, translate: `calc(-50% - ${side}px)` }], { duration: 180, easing: 'ease-out', fill: 'forwards' }).finished.then(() => leaving.remove(), () => leaving.remove());
    inner.animate([{ opacity: 0, translate: `calc(-50% + ${side}px)` }, { opacity: 1, translate: '-50%' }], { duration: 420, easing: SPRING });
  } else if (moved) inner.animate([{ opacity: 0 }, {}], 260);
  // Merged: the current tab slides beside the search field, or back to its place.
  const ends = [solo('.tabs [aria-current]'), solo('.dockfind .tab')];
  if (ends[0] && ends[1] && (from === 'search') !== (st.lift === 'search')) {
    const [old, tab] = st.lift === 'search' ? ends : ends.reverse();
    tab.animate([{ translate: `${(old.getBoundingClientRect().left - tab.getBoundingClientRect().left) / zoomed()}px` }, { translate: '0px' }], { duration: 420, easing: SPRING });
  }
  if (st.view === 'now' && !from !== !st.lift || st.view === 'merged' && (from ? from === 'song' && !st.lift : st.lift === 'song')) flyCover(!!st.lift);
};
// Now and Merged: the mini player's cover grows into the big one, or shrinks back.
const flyCover = opening => {
  const art = solo('.bigart') || solo('.mast .cv'), small = { transformOrigin: '0 0', transform: between(solo('.minip .main .cv').getBoundingClientRect(), art.getBoundingClientRect()) }, big = { transformOrigin: '0 0', transform: 'none' };
  art.animate(opening ? [small, big] : [big, small], { duration: 420, easing: SPRING });
};
// Yours and Merged: after a change, each tile glides to its new place and size.
const tilesNow = () => all('.solo .inner:not(.ghost) .mine .tile');
const places = () => Object.fromEntries(tilesNow().map(e => [e.dataset.tile, e.getBoundingClientRect()]));
const glide = (before, held, dropped) => {
  if (still.matches) return;
  const z = zoomed();
  tilesNow().forEach(e => {
    if (e === held) return;
    e.getAnimations().filter(x => x.id === 'glide').forEach(x => x.cancel());
    const a = before[e.dataset.tile], b = e.getBoundingClientRect();
    if (!a) return void e.animate([{ opacity: 0, scale: .9 }, {}], { duration: 250, easing: 'ease-out' });
    // The wiggle tilts each tile a little, so small differences don't count.
    const resized = Math.hypot(a.width - b.width, a.height - b.height) > 16, size = r => resized ? { width: `${r.width / z}px`, height: `${r.height / z}px`, zIndex: 3 } : e.dataset.tile === dropped ? { zIndex: 4 } : {};
    if (resized || Math.hypot(a.left - b.left, a.top - b.top) > 4) e.animate([{ transform: `translate(${(a.left - b.left) / z}px,${(a.top - b.top) / z}px)`, ...size(a) }, { transform: 'none', ...size(b) }], { id: 'glide', duration: 380, easing: SPRING });
  });
};
const rearrange = (change, dropped) => { const before = places(), edges = edgesNow(); change(); paint(); holdAt(edges).style.inset = ''; glide(before, null, dropped); if (dropped) solo(`.mine [data-tile=${dropped}]`)?.focus({ preventScroll: true }); };
// Merged: during a drag, tiles move and the glass grows without redrawing.
const resettle = () => {
  const tiles = tilesNow();
  const old = JSON.stringify(tilesHere()), undo = st.undo;
  setTiles(tiles.map(e => [e.dataset.tile, Object.keys(SHAPES).find(shape => e.classList.contains(`s-${shape}`))]));
  if (JSON.stringify(tilesHere()) === old) st.undo = undo; // Picking a tile up and putting it back changes nothing.
  if (st.view !== 'merged') return;
  const { cols } = fitting(1), { spots, rows } = pack(tilesHere(), cols), { high, tall } = fitting(rows);
  tiles.forEach((e, k) => { e.style.gridArea = spots[k]; });
  solo('.cells').innerHTML = cells(rows, cols);
  solo('.slots').style.setProperty('--row', `${high}px`);
  solo('.lifter').style.setProperty('--tall', `${tall}px`);
};
// The full player's parts. Each has its look in the now playing panel, then its look at full size.
const pieces = full => {
  const z = zoomed(), px = v => `${v / z}px`, rect = e => e.getBoundingClientRect(), face = solo('.songface'), outer = rect(full), glass = rect(solo('.lifter'));
  const look = (e, keys) => { const now = getComputedStyle(e); return Object.fromEntries(keys.map(key => [key, now[key]])); };
  const pair = (to, from, keys) => [to, look(from, keys), look(to, keys)];
  const box = (name, inPanel, sizes = []) => {
    const to = full.querySelector(name), a = rect(face.querySelector(inPanel)), b = rect(to), size = r => Object.fromEntries(sizes.map(key => [key, px(r[key])]));
    return [to, { translate: `${px(a.left - b.left)} ${px(a.top - b.top)}`, ...size(a) }, { translate: '0px 0px', ...size(b) }];
  };
  const art = box('.bleed', '.mast .cv', ['width', 'height']), title = box('.name', '.mast .name', ['width']);
  const cards = ['.panel:not(.queuecard)', '.queuecard'].filter(name => face.querySelector(name)), bodies = '.panel>:last-child', tab = '.seg [aria-pressed=true]';
  Object.assign(art[1], { borderRadius: getComputedStyle(face.querySelector('.mast .cv')).borderRadius, '--fade-x': '100%', '--fade-y': '100%' });
  Object.assign(art[2], { borderRadius: '0px', '--fade-x': '70%', '--fade-y': '60%' });
  // The title's row keeps its full height, so the smaller title doesn't move the parts around it.
  const from = rect(face.querySelector('.mast .name')), to = rect(title[0]);
  title[1].translate = `${px(from.left - to.left)} ${px(from.top + from.height / 2 - to.top - to.height / 2)}`;
  title[1].height = title[2].height = px(to.height);
  const buttons = all('.transport button', face), lines = all('.ly button', face);
  return [
    [full, { clipPath: `inset(${px(glass.top - outer.top)} ${px(outer.right - glass.right)} ${px(outer.bottom - glass.bottom)} ${px(glass.left - outer.left)} round 34px)` }, { clipPath: 'inset(0px 0px 0px 0px round 0px)' }],
    [full, { opacity: 1 }, { opacity: 0 }, '::before'],
    [full.querySelector('.shutfull'), { opacity: 0 }, { opacity: 1 }],
    art, title, ...cards.map(name => box(name, name, ['width', 'height'])), box('.lyricline', '.lyricline'), box('.seekbox', '.seekbox', ['width']),
    // A folded card's contents and its tab fade in.
    ...all(bodies, full).map((e, k) => pair(e, all(bodies, face)[k], ['opacity'])),
    pair(full.querySelector(tab), face.querySelector(`.seg [data-do="${full.querySelector(tab).dataset.do}"]`), ['backgroundColor']),
    pair(full.querySelector('.name .words b'), face.querySelector('.name .words b'), ['fontSize', 'lineHeight']),
    ...all('.transport button', full).map((e, k) => [e, { transformOrigin: '0px 0px', transform: between(rect(buttons[k]), rect(e)) }, { transformOrigin: '0px 0px', transform: 'none' }]),
    ...all('.ly button', full).filter((_, k) => lines[k]).map((e, k) => pair(e, lines[k], ['fontSize', 'lineHeight'])),
  ];
};
// The now playing panel grows into the full player, then shrinks back. Pressing the button halfway carries on from where each part is.
let growth = null;
const grow = () => {
  const old = solo('.full'), scrollBack = old && scrolls(old), opening = st.full;
  const mid = old && growth?.full === old && growth.parts.map(([e, small, , pseudo]) => {
    const now = getComputedStyle(e, pseudo);
    return Object.fromEntries(Object.keys(small).map(key => [key, key.startsWith('--') ? now.getPropertyValue(key) : now[key]]));
  });
  const dim = growth ? +getComputedStyle(solo('.dockrow')).opacity : +opening;
  growth?.moves.forEach(move => move.cancel());
  paint();
  const full = opening ? solo('.full') : old;
  if (!opening) { // paint() removed the old player. It goes back on top until it has shrunk.
    all('[data-keep]', full).forEach(e => e.removeAttribute('data-keep'));
    full.inert = true;
    solo().append(full);
    scrollBack();
  }
  const parts = pieces(full);
  const moves = parts.map(([e, small, big, pseudoElement], k) => {
    const [first, last] = opening ? [small, big] : [big, small];
    return e.animate([mid?.[k] || first, last], { duration: 560, easing: SPRING, fill: 'forwards', pseudoElement });
  });
  // The dock fades out on top of the growing player, then fades back in. It stays on top until everything stops.
  moves.push(solo('.dockrow').animate([{ opacity: dim, zIndex: 21 }, { opacity: +!opening, zIndex: 21 }], opening ? { duration: 160, fill: 'both' } : { duration: 260, delay: 120, fill: 'both' }));
  // By now the player matches the panel, so fading it out brings back only the full screen button.
  if (!opening) moves.push(full.animate({ opacity: [1, 0] }, { duration: 160, delay: 400, fill: 'forwards' }));
  const mine = growth = { full, parts, moves };
  // As the lyrics change size, the current line stays in place.
  const follow = () => { if (growth === mine) { tick(true); requestAnimationFrame(follow); } };
  follow();
  Promise.all(moves.map(move => move.finished)).then(() => {
    if (!opening) full.remove();
    moves.forEach(move => move.cancel());
    if (growth === mine) growth = null;
  }, () => {}); // Another press cancelled it.
};
// One card opens while the other folds.
const fold = () => {
  const cards = () => solo('.songface .twocards'), rows = () => getComputedStyle(cards()).gridTemplateRows;
  const bodies = () => all('.songface .twocards>.panel>:last-child').map(e => [e, getComputedStyle(e).opacity]);
  const from = rows(), seen = bodies();
  paint();
  if (still.matches) return;
  bodies().forEach(([e, opacity], k) => e.animate({ opacity: [seen[k][1], opacity], visibility: ['visible', 'visible'] }, 240));
  const move = cards().animate({ gridTemplateRows: [from, rows()] }, { duration: 420, easing: SPRING });
  const follow = () => { tick(true); if (move.playState === 'running') requestAnimationFrame(follow); };
  follow();
};
const focusFind = () => { const input = solo('[data-find]'); if (input) { input.focus({ preventScroll: true }); input.setSelectionRange(input.value.length, input.value.length); } };
const draw = moving => {
  if (solo()?.matches(`.uplift.w-${st.view}`) && solo().dataset.lift !== st.lift) return raise();
  if (st.lift === 'song' && solo('.songface') && st.full === !solo('.full:not([inert])')) {
    (still.matches ? paint : grow)();
    return solo(st.full ? '.shutfull' : '.tofull').focus({ preventScroll: true });
  }
  if (st.lift === 'song' && !st.full && solo('.songface [data-open]') && st.peek !== !!solo('.songface [data-open=talk]')) return fold();
  if (!moving || !document.startViewTransition || still.matches) return paint();
  const move = document.startViewTransition(paint);
  move.ready.catch(() => {}); // A second quick click skips this animation.
  return move;
};
// Opening the full player moves focus into it. Closing the player, or Merged's panel, moves focus back to the button that opened it.
// Merged's search keeps focus in its field.
let wasFull = false, opener = 'full';
const refocus = (lifted, drawn) => {
  Promise.resolve(drawn?.updateCallbackDone).then(() => {
    const closed = wasFull && !st.full;
    wasFull = st.full;
    if (st.full) return void (document.activeElement.closest('.full') || solo('.shutfull')?.focus({ preventScroll: true }));
    if (closed && document.activeElement === document.body) return all(`.solo [data-do="${opener}"]`).find(e => !e.closest('[inert]') && e.checkVisibility({ visibilityProperty: true }))?.focus({ preventScroll: true });
    if (st.view !== 'merged' || !lifted) return;
    if (document.activeElement !== document.body && !document.activeElement.closest('.dockfind')) return;
    if (st.lift === 'search') focusFind();
    else if (!st.lift) (solo(`.dockrow [data-do="lift:${lifted}"]`) || solo('.dock .tab[aria-current]'))?.focus({ preventScroll: true });
  });
};
const EDITS = new Set(['shape', 'size', 'remove', 'add', 'reset', 'undo']);
const run = what => {
  const cutAt = what.indexOf(':'), verb = cutAt < 0 ? what : what.slice(0, cutAt), rest = cutAt < 0 ? '' : what.slice(cutAt + 1);
  if (EDITS.has(verb)) {
    const at = tilesHere().findIndex(x => x[0] === rest);
    rearrange(() => DO[verb](...rest.split(':')));
    if (document.activeElement === document.body) { // The focused button or tile is gone, so focus moves next to where it was.
      const left = tilesHere(), tile = verb === 'add' ? rest : verb === 'remove' && left[Math.min(at, left.length - 1)]?.[0];
      (tile ? solo(`.mine [data-tile=${tile}]`) : solo('.facehead :is([data-do=undo],[data-do=reset])') || solo('.facehead .chips button'))?.focus({ preventScroll: true });
    }
    if (verb === 'add') { const list = solo('.mine'); list.scrollTo({ top: list.scrollHeight, behavior: still.matches ? 'auto' : 'smooth' }); }
    return;
  }
  const lifted = st.lift, order = PAGES.map(p => p[0]), from = order.indexOf(st.page), cross = all('.forget').indexOf(document.activeElement), queued = verb === 'play' && document.activeElement.closest('.queuecard');
  if (st.lift === 'search' && st.find.trim() && ['play', 'list'].includes(verb)) st.searches = [st.find.trim(), ...st.searches.filter(x => x.toLowerCase() !== st.find.trim().toLowerCase())].slice(0, 8);
  DO[verb](...(verb === 'toast' ? [rest] : rest.split(':')));
  if (verb === 'full' && st.full) opener = what;
  const to = order.indexOf(st.page), slides = st.view === 'boards' && verb === 'go' && from >= 0 && to >= 0 && from !== to;
  document.documentElement.dataset.move = slides ? (to > from ? 'next' : 'prev') : 'grow';
  const drawn = draw(MOVES.has(verb));
  if (verb === 'search' && st.search) Promise.resolve(drawn?.updateCallbackDone).then(() => all('[data-search]')[0]?.focus());
  refocus(lifted, drawn);
  if (['find', 'again', 'unfind'].includes(verb) || (verb === 'lift' && st.lift)) focusFind();
  if (verb === 'lift' && st.lift === 'song') solo('.songface .go')?.focus({ preventScroll: true });
  if (verb === 'peek') solo('.songface .queuecard .main').focus({ preventScroll: true });
  if (queued) { // The chosen song has left Up Next, so start again from the top.
    const list = solo(`${st.full ? '.full' : '.songface'} .queuecard .list`);
    list.scrollTop = 0;
    list.querySelector('.main').focus({ preventScroll: true });
  }
  if (verb === 'forget') (all('.forget')[cross] || all('.forget').pop() || solo('.clock'))?.focus({ preventScroll: true });
};
const sized = () => {
  const [w, h] = windowSize();
  all('.fit').forEach(box => {
    const one = st.view !== 'all';
    const room = one ? Math.max(260, innerHeight - box.getBoundingClientRect().top - scrollY - 24) : Infinity;
    const zoom = Math.min(1, box.clientWidth / w, room / h);
    const it = box.querySelector('.win');
    Object.assign(it.style, { width: `${w}px`, height: `${h}px`, zoom });
    const board = it.querySelector('.lifter');
    if (!board) return;
    // Closed, Lift's board sits exactly behind the dock. Parts also needs the dock's sides, and Steps its halfway height.
    const outer = it.getBoundingClientRect(), dock = it.querySelector('.dock').getBoundingClientRect(), px = v => `${v * w / outer.width}px`, small = w <= 1000;
    const sides = { '--dl': px(dock.left - outer.left), '--dr': px(outer.right - dock.right), '--dw': px(dock.width) };
    sides['--from'] = `${px(dock.top - outer.top)} ${sides['--dr']} ${px(outer.bottom - dock.bottom)} ${sides['--dl']}`;
    sides['--half'] = `${small ? h - 118 - 196 : h - 140 - ((h - 290) * 3 / 8 + 24)}px`;
    // Content grows out of the part you pressed.
    const inner = it.querySelector('.inner'), part = it.querySelector(`.dockrow [data-do="lift:${st.lift || st.was}"]`)?.getBoundingClientRect();
    if (part && inner) sides['--ox'] = `${(part.left + part.width / 2 - outer.left) * w / outer.width - (w - inner.offsetWidth) / 2}px`;
    Object.entries(sides).forEach(([key, value]) => board.style.setProperty(key, value));
  });
};
let lastLine = -1;
const tick = force => {
  const max = length(), p = st.t / max * 100, at = line();
  all('.seek').forEach(e => { if (document.activeElement !== e || !e.matches(':active')) e.value = st.t; e.style.setProperty('--p', `${p}%`); e.setAttribute('aria-valuetext', `${clock(st.t)} of ${song().dur}`); });
  all('[data-fill]').forEach(e => e.style.setProperty('--p', `${p}%`));
  all('[data-t]').forEach(e => { e.textContent = clock(st.t); });
  all('[data-left]').forEach(e => { e.textContent = song().dur; });
  all('[data-lyric]').forEach(e => { e.textContent = LYRICS[at]; });
  all('[data-line]').forEach(e => e.classList.toggle('now', +e.dataset.line === at));
  if (force || at !== lastLine) all('.ly').forEach(box => { const now = box.querySelector('.now'); box.scrollTo({ top: now.offsetTop - box.clientHeight * .3, behavior: force || still.matches ? 'auto' : 'smooth' }); });
  lastLine = at;
};

document.getElementById('views').innerHTML = [['all', 'All'], ...KEYS.slice(0, 6).map(key => [key, titled(key)])].map(([key, text]) => act(`view:${key}`, text)).join('');
// The smallest window has no room for the fourth column, so it starts closed there.
document.getElementById('size').addEventListener('change', ({ target }) => { st.side = target.value.startsWith('880') ? '' : 'queue'; paint(); });
addEventListener('resize', sized);
let skipClick = false;
document.addEventListener('click', event => {
  if (skipClick) return;
  const button = event.target.closest('[data-do]');
  if (button) run(button.dataset.do);
  else if (st.pop && !event.target.closest('.pop')) { st.pop = ''; draw(false); }
  else if (event.target.closest('.shade')) run(`lift:${st.lift}`);
});
document.addEventListener('input', event => {
  if (event.target.matches('.seek')) { st.t = +event.target.value; tick(); }
  if (event.target.matches('[data-find]')) {
    st.find = event.target.value;
    if (!st.find.trim()) st.only = 'All';
    solo('.findbody').innerHTML = st.view === 'merged' ? searchBody() : matches(st.find) || EMPTY[st.view]();
    all('.findtop .chips button').forEach(b => b.setAttribute('aria-pressed', b.textContent === st.find));
    return tick(true);
  }
  if (!event.target.matches('[data-search]')) return;
  const had = !!st.q, { selectionStart: caret } = event.target;
  st.q = event.target.value;
  const box = document.querySelector('[data-results]');
  if (box && (had === !!st.q || st.search)) { box.innerHTML = found(); return; }
  draw(false);
  const input = document.querySelector('[data-search]');
  input.focus(); input.setSelectionRange(caret, caret);
});
// Stage: scrolling down slims the player, reaching the top brings it back.
document.addEventListener('scroll', ({ target }) => {
  if (!target.classList?.contains('feed') || Date.now() - (st.stageAt || 0) < 500) return;
  const to = st.stage === 'open' && target.scrollTop > 40 && target.scrollHeight > target.clientHeight + 500 ? 'slim' : st.stage === 'slim' && target.scrollTop < 4 ? 'open' : '';
  if (to) { st.stage = to; st.stageAt = Date.now(); const stage = document.querySelector('.stage'); stage.classList.remove('open', 'slim'); stage.classList.add(to); }
}, true);
// Dragging: Steps' handle changes the board's height. Yours and Merged move tiles, and Merged's corners resize them.
let drag = null, press = null;
const unpress = () => { clearTimeout(press?.timer); press = null; };
const pickUp = (tile, x, y) => { drag = { tile, x, y, z: zoomed() }; tile.classList.add('held'); };
document.addEventListener('pointerdown', event => {
  if (event.button) return;
  const handle = event.target.closest('.solo .grab'), tile = event.target.closest('.solo .editing .tile'), pull = event.target.closest('.solo .pull'), z = zoomed();
  if (handle) drag = { board: handle.closest('.lifter'), y: event.clientY, top: (handle.getBoundingClientRect().top - solo().getBoundingClientRect().top) / z, z };
  else if (pull) {
    const list = solo('.mine').getBoundingClientRect(), { cols } = fitting(1), high = parseFloat(solo('.slots').style.getPropertyValue('--row'));
    drag = { pull, tile, x: event.clientX, y: event.clientY, start: SHAPES[tilesHere().find(x => x[0] === tile.dataset.tile)[1]], cell: [(high + 12) * z, (list.width + 12 * z) / cols] };
    pull.setPointerCapture(event.pointerId);
    tile.classList.add('pulled');
  } else if (tile && !event.target.closest('button')) pickUp(tile, event.clientX, event.clientY);
  // Merged: like on a phone, holding a tile starts editing and picks it up.
  const held = !drag && event.target.closest('.solo .w-merged .slots .tile');
  if (held && !event.target.closest('input')) press = { x: event.clientX, y: event.clientY, timer: setTimeout(() => {
    const { x, y } = press;
    press = null;
    run('edit');
    pickUp(solo(`.mine [data-tile=${held.dataset.tile}]`), x, y);
  }, 500) };
});
document.addEventListener('pointermove', ({ clientX, clientY }) => {
  if (press && Math.hypot(clientX - press.x, clientY - press.y) > 6) unpress();
  if (!drag) return;
  if (drag.pull) {
    const [high, wide] = [clientY - drag.y, clientX - drag.x].map((by, k) => Math.max(1, Math.min(2, Math.round(drag.start[k] + by / drag.cell[k]))));
    if (Math.hypot(clientX - drag.x, clientY - drag.y) > 4) drag.moved = true;
    const shape = Object.keys(SHAPES).find(key => SHAPES[key][0] === high && SHAPES[key][1] === wide);
    if (drag.tile.classList.contains(`s-${shape}`)) return;
    const before = places();
    Object.keys(SHAPES).forEach(key => drag.tile.classList.toggle(`s-${key}`, key === shape));
    resettle();
    return glide(before);
  }
  if (drag.board) {
    const by = (clientY - drag.y) / drag.z;
    if (!drag.moved && Math.abs(by) < 4) return;
    drag.moved = true;
    drag.by = by;
    drag.board.style.transition = 'none';
    drag.board.style.top = `${Math.min(parseFloat(solo().style.height) - 90, Math.max(60, drag.top + by))}px`;
    return;
  }
  const { tile, z } = drag, follow = () => { tile.style.translate = `${(clientX - drag.x) / z}px ${(clientY - drag.y) / z}px`; };
  follow();
  // Near the top or bottom edge, a full board scrolls.
  const list = tile.closest('.mine'), edge = list.getBoundingClientRect(), dir = clientY < edge.top + 36 ? -1 : clientY > edge.bottom - 36 ? 1 : 0, top = list.scrollTop;
  if (dir) { list.scrollTop += dir * 14; drag.y -= (list.scrollTop - top) * z; follow(); }
  const over = document.elementsFromPoint(clientX, clientY).map(e => e.closest('.solo .editing .tile')).find(e => e && e !== tile);
  if (!over || over.getAnimations().some(a => a.id === 'glide')) return;
  const tiles = tilesNow(), before = places(), was = tile.getBoundingClientRect();
  over[tiles.indexOf(tile) < tiles.indexOf(over) ? 'after' : 'before'](tile);
  resettle();
  const is = tile.getBoundingClientRect();
  drag.x += is.left - was.left; drag.y += is.top - was.top; // Its place changed, so keep it under the pointer.
  follow();
  glide(before, tile);
});
const noClick = () => { skipClick = true; setTimeout(() => { skipClick = false; }); };
const drop = event => {
  unpress();
  if (!drag) return;
  const { board, moved, by, top, tile, pull } = drag;
  drag = null;
  if (pull) {
    tile.classList.remove('pulled');
    if (moved) { noClick(); rearrange(resettle, tile.dataset.tile); }
  } else if (tile) {
    noClick();
    rearrange(resettle, tile.dataset.tile); // Redrawing also updates the Reset button.
  } else if (moved) {
    // It goes to the nearest height, counting a little extra in the direction of the drag.
    const high = parseFloat(solo().style.height), stops = { board: 66, half: parseFloat(board.style.getPropertyValue('--half')), '': high - 98 }, at = top + by * 1.3;
    st.lift = Object.keys(stops).reduce((a, b) => Math.abs(stops[b] - at) < Math.abs(stops[a] - at) ? b : a);
    raise();
    noClick();
  }
};
addEventListener('pointerup', drop);
addEventListener('pointercancel', drop);
let wheelAt = 0;
document.addEventListener('wheel', event => {
  if (st.view !== 'steps' || st.full || !event.target.closest('.solo :is(.grab, .dockrow)')) return;
  event.preventDefault();
  const steps = ['', 'half', 'board'], to = steps[steps.indexOf(st.lift) + (event.deltaY < 0 ? 1 : -1)];
  if (to === undefined || Math.abs(event.deltaY) < 4 || Date.now() - wheelAt < 450) return;
  wheelAt = Date.now();
  st.lift = to;
  raise();
}, { passive: false });
document.addEventListener('keydown', event => {
  const typing = event.target.matches('input, select');
  if (event.key === 'Escape') {
    const lifted = st.lift;
    if (st.pop) st.pop = ''; else if (st.full) st.full = false; else if (st.search || st.q) { st.search = false; st.q = ''; } else if (st.edit) return void run('edit'); else if (st.lift) st.lift = ''; else if (st.page === 'list' && ['dock', 'boards', 'lift', 'swap'].includes(st.view)) DO.back(); else if (st.tile) st.tile = ''; else if (st.view === 'swap' && st.slots[0] !== 'home') DO.swap('home'); else if (st.stage === 'fill') st.stage = 'open'; else if (st.sheet) st.sheet = false; else return;
    document.documentElement.dataset.move = 'grow';
    return refocus(lifted, draw(true));
  }
  const mine = event.target.matches('.solo .editing .tile') && event.target.dataset.tile, by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -1, ArrowDown: 1 }[event.key];
  if (mine && st.view === 'merged' && (event.key === 'Delete' || event.key === 'Backspace' || (by && event.shiftKey))) {
    event.preventDefault();
    const tiles = tilesHere(), at = tiles.findIndex(x => x[0] === mine);
    if (by) {
      const size = [...SHAPES[tiles[at][1]]];
      size[/Left|Right/.test(event.key) ? 1 : 0] = by > 0 ? 2 : 1;
      run(`shape:${mine}:${Object.keys(SHAPES).find(key => String(SHAPES[key]) === String(size))}`);
      solo(`.mine [data-tile=${mine}]`).focus();
    } else run(`remove:${mine}`);
    return;
  }
  if (mine && by) {
    event.preventDefault();
    const tiles = [...tilesHere()], at = tiles.findIndex(x => x[0] === mine), to = at + by;
    if (tiles[to]) rearrange(() => { [tiles[at], tiles[to]] = [tiles[to], tiles[at]]; setTiles(tiles); });
    solo(`.mine [data-tile=${mine}]`).focus();
    return;
  }
  if (event.target.matches('.w-merged [data-find]') && ['Enter', 'ArrowDown'].includes(event.key)) {
    const next = solo(st.find.trim() && event.key === 'Enter' ? '.findbody .cta' : '.findbody .tb button');
    if (next) { event.preventDefault(); if (event.key === 'Enter' && st.find.trim()) next.click(); else if (event.key === 'ArrowDown') next.focus(); }
    return;
  }
  const col = event.target.closest('.col');
  if (col && ['ArrowDown', 'ArrowUp'].includes(event.key) && !typing) {
    const lines = all('.line, .row .main', col), next = lines[lines.indexOf(event.target) + (event.key === 'ArrowDown' ? 1 : -1)];
    if (next) { event.preventDefault(); next.focus(); if (next.matches('.line') && /^(place|entry):/.test(next.dataset.do)) run(next.dataset.do); }
    return;
  }
  if (typing || event.ctrlKey || event.metaKey || event.altKey) return;
  if (st.view === 'find' && !st.full && /^\p{L}$/u.test(event.key)) {
    event.preventDefault();
    st.find = st.lift ? st.find + event.key : event.key;
    st.lift = 'board';
    draw(false);
    return focusFind();
  }
  const pressed = event.key.toUpperCase(), to = pressed === '0' ? 'all' : KEYS.find(key => TAG[key] === pressed);
  if (to) run(`view:${to}`);
  else if (pressed === 'L' && LAYOUTS[st.view]?.open && !st.full) run(`lift:${st.view === 'steps' ? { '': 'half', half: 'board', board: 'board' }[st.lift] : st.lift || 'board'}`);
  else if (pressed === '/' && st.view === 'merged' && !st.full && st.lift !== 'search') { event.preventDefault(); run('lift:search'); }
  else if (event.key === ' ' && !event.target.closest('button')) { event.preventDefault(); run('toggle'); }
});
setInterval(() => {
  if (!st.on || drag) return;
  st.t += st.speed;
  if (st.t >= length()) run('next'); else tick();
}, 1000);
paint();
}
