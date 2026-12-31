// Pages to measure with: an article repeated to a size, and as many small ones as asked.

const words = 'pump seal ring valve pressure flow rotor shaft bearing check open close guide manual torque bolt the a of and in to with for from by'.split(' ');
let seed = 7;
const random = below => (seed = (seed * 48271) % 2147483647) % below;
const say = count => {
  const text = Array.from({ length: count }, () => words[random(words.length)]).join(' ');
  return `${text[0].toUpperCase()}${text.slice(1)}.`;
};

const section = at => `<section class="c${at % 7} card"><h2 id="s${at}">${say(4)}</h2><div class="w">
<p>${say(30)} <a href="/p/${at}">${say(3)}</a> ${say(20)} <strong>${say(2)}</strong> and <em>${say(2)}</em> <code>x_${at}</code>.</p>
<ul><li>${say(8)}</li><li><span>${say(5)}</span><ul><li>${say(4)}</li></ul></li></ul>
<div style="display:none"><p>${say(10)}</p></div>
<pre><code class="language-js">let a = ${at};
  call(a);</code></pre>
<table><tr><th>A</th><th>B</th></tr><tr><td>${say(2)}</td><td>${at}</td></tr></table></div><blockquote>${say(15)}</blockquote></section>`;

const STYLE = 'body{font:16px sans-serif}.card{padding:4px}.card .w>p{margin:1em}.c1 a{color:red}nav a{margin-right:1em}';

export function article(bytes, title = 'Article') {
  const parts = [];
  for (let size = 0, at = 0; size < bytes; at++) {
    parts.push(section(at));
    size += parts.at(-1).length;
  }
  return `<!doctype html><html lang="en"><head><title>${title}</title><link rel="stylesheet" href="/style.css"><script src="/app.js" defer></script></head>
<body><nav><a href="/">Home</a><a href="/docs">Docs</a></nav><main><h1>${title}</h1>${parts.join('\n')}</main><footer>Copyright</footer></body></html>`;
}

export const assets = {
  '/style.css': ['text/css', STYLE],
  '/app.js': ['text/javascript', 'document.documentElement.dataset.ready = "1";'],
};
