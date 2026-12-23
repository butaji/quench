// The blog, written by Quench itself: node blog/post.mjs writes the whole site to target/site (node is a link to quench).
// node blog/post.mjs publish also commits it as docs/ on v2-merged, the branch quench.run is served from, and pushes.
// A post is posts/NNN-NAME.html: its facts, one a line, a blank line and its HTML. NNN is its place in time. The page
// around it, the links to its neighbours, the index, the feed, the sitemap and the home page's news come from the facts.
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..'), out = root + '/target/site', site = 'https://quench.run', blog = site + '/blog/';
const read = (name) => readFileSync(root + '/' + name, 'utf8');
const write = (name, text) => writeFileSync(out + '/' + name, text);
const fill = (text, facts) => text.replace(/\{(\w+)\}/g, (_, name) => facts[name]);
const months = 'January February March April May June July August September October November December'.split(' ');
const day = (date) => `${+date.slice(8)} ${months[date.slice(5, 7) - 1]} ${date.slice(0, 4)}`;
const time = (post) => `<time datetime="${post.date}">${day(post.date)}</time>`;
const plain = (text) => text.replace(/&(?:#x27|quot|lt|gt|amp);/g, (e) => ({ '&#x27;': "'", '&quot;': '"', '&lt;': '<', '&gt;': '>', '&amp;': '&' })[e]);
// JSON-LD with a space after each comma and colon
const json = (x) => Array.isArray(x) ? `[${x.map(json).join(', ')}]`
  : typeof x === 'object' ? `{${Object.entries(x).map(([k, v]) => `${json(k)}: ${json(v)}`).join(', ')}}` : JSON.stringify(x);

const posts = readdirSync(root + '/blog/posts').sort().map((file) => {
  const text = read('blog/posts/' + file), end = text.indexOf('\n\n');
  const facts = Object.fromEntries(text.slice(0, end).split('\n').map((l) => [l.slice(0, l.indexOf(' ')), l.slice(l.indexOf(' ') + 1)]));
  const name = file.slice(4, -5);
  return { ...facts, name, path: `/blog/${name}/`, url: `${blog}${name}/`, body: text.slice(end + 2) };
});
const latest = posts.at(-1), newest = posts.toReversed(), page = read('blog/page.html');
const quench = { '@type': 'Organization', name: 'Quench', url: site };

function article(post, i) {
  const { title, lead, url, date } = post, before = posts[i - 1], after = posts[i + 1];
  const facts = json({ '@context': 'https://schema.org', '@type': 'BlogPosting', headline: plain(title), description: plain(lead), datePublished: date,
    dateModified: date, url, image: site + '/og.png', author: quench, publisher: quench, mainEntityOfPage: url, keywords: plain(post.words) });
  const earlier = before ? `<a class="tile navt" href="${before.path}"><span class="mono">← earlier · ${day(before.date)}</span><b>${before.title}</b></a>`
    : '<div class="tile navt empty"></div>';
  const later = after ? `<a class="tile navt right" href="${after.path}"><span class="mono">later · ${day(after.date)} →</span><b>${after.title}</b></a>`
    : '<a class="tile navt right" href="/blog/"><span class="mono">that is the latest →</span><b>All posts</b></a>';
  const main = `<article>
<header class="frame hero">
<div class="tile orange side"><div class="stripes"></div><div class="vt">${post.side.split(' | ').map((s) => `<span>${s}</span>`).join('')}</div></div>
<div class="tile title">
<p class="mono meta"><a href="/blog/">blog</a> / ${time(post)} · ${post.minutes} min read · ${post.tag}</p>
<h1>${title}</h1>
<p class="lead">${lead}</p>
</div>
<div class="tile metal" aria-hidden="true"></div>
</header>
<div class="frame"><div class="tile prose">
${post.body}</div></div>
</article>
<nav class="frame cols-2" aria-label="More posts">${earlier}${later}</nav>`;
  return fill(page, { title: title + ' · Quench blog', lead, url, facts, main, type: 'article', published: `\n<meta property="article:published_time" content="${date}" />` });
}

function index() {
  const card = (post) => `<a class="tile card${post === latest ? ' wide feature' : ''}" href="${post.path}">
<span class="mono meta">${time(post)} · ${post.tag} · ${post.minutes} min</span>
<h2>${post.title}</h2>
<p>${post.lead}</p>
<span class="mono more">read →</span>
</a>`;
  // the newest card takes a whole row; the others go in pairs
  const filler = posts.length % 2 ? '' : '<div class="tile filler" aria-hidden="true"><div class="stripes"></div></div>';
  const facts = json({ '@context': 'https://schema.org', '@type': 'Blog', name: 'Quench blog', url: blog,
    blogPost: newest.map((p) => ({ '@type': 'BlogPosting', headline: plain(p.title), url: p.url, datePublished: p.date })) });
  return fill(page, { title: 'Quench blog: one interpreter, every tier derived from it', url: blog, facts, type: 'website', published: '',
    lead: 'Engineering notes from Quench: QuenchCode, partial evaluation and the Futamura projections, the Cranelift printer, and measuring against lua5.4, LuaJIT and C.',
    main: `${read('blog/hello.html')}<section class="frame cols-2" aria-label="Posts">\n${newest.map(card).join('')}${filler}\n</section>` });
}

const feed = () => `<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom"><title>Quench blog</title><subtitle>One interpreter, every tier derived from it</subtitle>
<link href="${blog}feed.xml" rel="self"/><link href="${blog}"/><id>${blog}</id><updated>${latest.date}T12:00:00Z</updated>
<author><name>Quench</name></author>
${newest.map((p) => `<entry><title>${p.title}</title><link href="${p.url}"/><id>${p.url}</id>
<updated>${p.date}T12:00:00Z</updated><summary>${p.lead}</summary></entry>\n`).join('')}</feed>
`;

rmSync(out, { recursive: true, force: true });
execFileSync('cp', ['-r', root + '/docs', out]);
posts.forEach((post, i) => { mkdirSync(out + post.path); write(post.path + 'index.html', article(post, i)); });
write('blog/index.html', index());
write('blog/feed.xml', feed());
const place = (url, date) => `  <url><loc>${url}</loc><lastmod>${date}</lastmod></url>\n`;
write('sitemap.xml', read('docs/sitemap.xml').replace('</urlset>', place(blog, latest.date) + newest.map((p) => place(p.url, p.date)).join('') + '</urlset>'));
write('index.html', read('docs/index.html').replace('<!-- daily:latest -->', `$&<li><a class="tlink" href="${latest.path}">${latest.title}</a></li>`)
  .replace('<!-- daily:count -->', `$&All ${posts.length} posts`));
console.log(`${posts.length} posts, the latest ${latest.url}, in ${out}`);

if (process.argv[2] === 'publish') {
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', env: { ...process.env, GIT_INDEX_FILE: root + '/target/site.index' } }).trim();
  git('fetch', '-q', 'origin', 'v2-merged');
  const parent = git('rev-parse', 'FETCH_HEAD');
  git('read-tree', '--empty');
  git('--work-tree=' + out, 'add', '-A', '-f', out);
  const docs = git('write-tree');
  git('read-tree', parent);
  git('rm', '-r', '-q', '--cached', 'docs');
  git('read-tree', '--prefix=docs/', docs);
  const commit = git('commit-tree', git('write-tree'), '-p', parent, '-m', `Site: ${plain(latest.title)} (docs/ from ${git('rev-parse', '--short', 'HEAD')})`);
  git('push', '-q', 'origin', `${commit}:refs/heads/v2-merged`);
  console.log(`published ${commit}`);
}
