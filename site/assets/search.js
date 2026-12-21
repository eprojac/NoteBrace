// The search of the manual. It finds by words and by what they mean, as the search in NoteBrace's settings does:
// this is crates/meaning written again for the browser, with the same table of word vectors (potion-base-2M by
// the Minish Lab, MIT licence). Everything happens on this device; nothing typed leaves the page.
(function () {
  'use strict';

  // ---------------------------------------------------------------- words (crates/meaning/src/words.rs)

  var EMPTY = new Set(['a', 'an', 'and', 'are', 'as', 'at', 'be', 'by', 'can', 'do', 'does', 'for', 'from', 'how', 'i', 'in', 'is', 'it', 'its',
    'me', 'my', 'not', 'of', 'on', 'or', 'out', 'so', 'that', 'the', 'this', 'to', 'up', 'what', 'when', 'which', 'with', 'you', 'your']);
  var ENDINGS = ['ings', 'ing', 'ies', 'ed', 'es', 'ly', 'er', 's'];
  var ALNUM = /[\p{Alphabetic}\p{N}]/u;
  var NOT_ALNUM = /[^\p{Alphabetic}\p{N}]+/u;
  var encoder = new TextEncoder();
  function bytes(s) { return encoder.encode(s).length; }

  function plain(text) {
    return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
  }
  function stem(word) {
    for (var i = 0; i < ENDINGS.length; i++) {
      var end = ENDINGS[i];
      if (word.endsWith(end)) {
        var rest = word.slice(0, -end.length);
        if (bytes(rest) > 3) return rest;
      }
    }
    return word;
  }
  function split(text) { return plain(text).split(NOT_ALNUM).filter(Boolean); }
  function stems(text) { return split(text).map(stem); }
  function telling(typed) {
    var words = split(typed);
    var told = words.filter(function (w) { return !EMPTY.has(w); }).map(stem);
    return told.length ? told : words;
  }
  function likeness(typed, word) {
    if (typed === word) return 1;
    var t = bytes(typed), w = bytes(word);
    if (t >= 2 && word.startsWith(typed)) return 0.55 + 0.4 * t / w;
    if (w >= 5 && typed.startsWith(word)) return 0.6;
    return 0;
  }
  // The places of the words of `text` that fit a typed word, to mark them.
  function marks(text, typed) {
    var told = telling(typed), found = [], re = /[\p{Alphabetic}\p{N}]+/gu, m;
    while ((m = re.exec(text))) {
      var word = stem(plain(m[0]));
      if (told.some(function (t) { return likeness(t, word) > 0; })) found.push([m.index, m.index + m[0].length]);
    }
    return found;
  }

  // ---------------------------------------------------------------- the table (crates/meaning/src/model.rs)

  var LONGEST = 64;
  var model = null;

  function load(root) {
    if (model) return model;
    model = Promise.all([
      fetch(root + 'search/words.bin').then(function (r) { return r.arrayBuffer(); }),
      fetch(root + 'search/words.txt').then(function (r) { return r.text(); }),
      fetch(root + 'search/entries.json').then(function (r) { return r.json(); })
    ]).then(function (got) {
      var table = new DataView(got[0]);
      var size = table.getUint32(0, true);
      var rows = new Int8Array(got[0], 4);
      var names = new Map();
      // As a map in Rust is made: a later row of the same name wins.
      got[1].split('\n').forEach(function (name, row) { if (name !== '') names.set(name, row); });
      var m = { size: size, rows: rows, names: names };
      m.index = new Index(got[2], m);
      return m;
    });
    return model;
  }

  function direction(m, text) {
    var sum = new Float32Array(m.size);
    pieces(plain(text), m.names).forEach(function (row) {
      var at = row * m.size;
      for (var i = 0; i < m.size; i++) sum[i] += m.rows[at + i];
    });
    var length = 0;
    for (var i = 0; i < m.size; i++) length += sum[i] * sum[i];
    length = Math.sqrt(length);
    if (length > 0) for (var j = 0; j < m.size; j++) sum[j] /= length;
    return sum;
  }
  function cosine(a, b) {
    var s = 0;
    for (var i = 0; i < a.length; i++) s += a[i] * b[i];
    return s;
  }
  function pieces(text, names) {
    var rows = [];
    text.split(/\s+/).filter(Boolean).forEach(function (part) {
      var rest = part;
      while (rest.length) {
        var first = String.fromCodePoint(rest.codePointAt(0));
        var end;
        if (ALNUM.test(first)) {
          var stop = rest.search(/[^\p{Alphabetic}\p{N}]/u);
          end = stop < 0 ? rest.length : stop;
        } else {
          end = first.length;
        }
        var cut_ = cut(rest.slice(0, end), names);
        if (cut_) rows.push.apply(rows, cut_);
        rest = rest.slice(end);
      }
    });
    return rows;
  }
  // One word as rows of the table, or nothing when a part of it is not there.
  function cut(word, names) {
    if (bytes(word) > LONGEST) return null;
    var chars = Array.from(word), rows = [], from = 0;
    while (from < chars.length) {
      var found = false;
      for (var end = chars.length; end > from; end--) {
        var name = (from > 0 ? '##' : '') + chars.slice(from, end).join('');
        var row = names.get(name);
        if (row !== undefined) { rows.push(row); from = end; found = true; break; }
      }
      if (!found) return null;
    }
    return rows;
  }

  // ---------------------------------------------------------------- the search (crates/meaning/src/index.rs)

  var TITLE = 1.0, WORDS = 0.9, DETAIL = 0.6, PLACE = 0.35, LETTERS = 0.7;
  var NEAR = [0.45, 0.55], FAR = [0.3, 0.35];

  function Known(entry, m) {
    var together = entry.title + '. ' + entry.detail;
    var texts = [entry.title, entry.detail, together].concat(entry.words);
    this.parts = texts.map(function (t) { return direction(m, t); });
    this.texts = texts.map(function (t) { return stems(t).map(function (w) { return [w, 1]; }); });
    this.whole = direction(m, entry.title + ' ' + entry.words.join(', '));
    var places = [[entry.title, TITLE], [entry.detail, DETAIL], [entry.place, PLACE]].concat(entry.words.map(function (w) { return [w, WORDS]; }));
    this.words = [];
    var self = this;
    places.forEach(function (p) { stems(p[0]).forEach(function (w) { self.words.push([w, p[1]]); }); });
  }
  Known.prototype.meaning = function (typed) {
    var best = 0;
    for (var i = 0; i < this.parts.length; i++) best = Math.max(best, cosine(this.parts[i], typed));
    return (best + Math.max(cosine(this.whole, typed), 0)) / 2;
  };
  Known.prototype.reason = function (meaning, typed) {
    var best = -1, at = -1;
    for (var i = 0; i < this.parts.length; i++) {
      var fit = cosine(this.parts[i], meaning) + LETTERS * share(this.texts[i], typed);
      if (at < 0 || fit > best) { best = fit; at = i; }
    }
    return at >= 3 ? at - 3 : null;
  };
  function share(text, typed) {
    var total = 0, found = 0;
    typed.forEach(function (t) {
      total += t[1];
      var best = 0;
      text.forEach(function (w) { best = Math.max(best, likeness(t[0], w[0]) * w[1]); });
      found += best * t[1];
    });
    return total > 0 ? found / total : 0;
  }

  function Index(entries, m) {
    this.m = m;
    this.entries = entries;
    this.known = entries.map(function (e) { return new Known(e, m); });
    var spread = this.spread = new Map();
    this.known.forEach(function (k) {
      new Set(k.words.map(function (w) { return w[0]; })).forEach(function (w) { spread.set(w, (spread.get(w) || 0) + 1); });
    });
  }
  Index.prototype.search = function (typed) {
    var m = this.m, all = this.known.length, spread = this.spread;
    var meaning = direction(m, typed);
    var words = telling(typed).map(function (w) { return [w, Math.log(1 + all / (1 + (spread.get(w) || 0)))]; });
    var scores = this.known.map(function (k, i) { return [i, k.meaning(meaning) + LETTERS * share(k.words, words)]; });
    scores.sort(function (a, b) { return b[1] - a[1]; });
    var best = scores.length ? scores[0][1] : 0;
    function passes(score, edge) { return score >= Math.max(edge[0], best * edge[1]); }
    var hits = [];
    for (var i = 0; i < scores.length && passes(scores[i][1], FAR); i++) {
      var s = scores[i];
      hits.push({
        entry: s[0], closeness: Math.min(Math.max(s[1] / (1 + LETTERS), 0), 1), near: passes(s[1], NEAR),
        word: this.known[s[0]].reason(meaning, words)
      });
    }
    return hits;
  };

  window.NoteBraceSearch = { load: load, direction: direction, telling: telling, stems: stems, marks: marks };

  // ---------------------------------------------------------------- the window of the search

  var KINDS = {
    page: '<path d="M14 3H6v18h12V7z"/><path d="M14 3v4h4"/>',
    section: '<path d="M4 6h16M4 12h10M4 18h13"/>',
    setting: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.2 4.2l2.1 2.1M17.7 17.7l2.1 2.1M2 12h3M19 12h3M4.2 19.8l2.1-2.1M17.7 6.3l2.1-2.1"/>',
    command: '<path d="m7 9 3 3-3 3"/><path d="M13 15h4"/><rect x="3" y="4" width="18" height="16" rx="2"/>',
    keys: '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>'
  };
  var GROUPS = { page: 'Pages', section: 'Pages', setting: 'Settings', command: 'Commands', keys: 'Keys' };
  var TRY = ['my eyes hurt at night', 'hide passwords while streaming', 'open a huge log', 'many cursors at once', 'make the text bigger'];

  function escape(s) {
    return s.replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; });
  }
  function marked(text, typed) {
    var out = '', at = 0;
    marks(text, typed).forEach(function (r) {
      out += escape(text.slice(at, r[0])) + '<mark>' + escape(text.slice(r[0], r[1])) + '</mark>';
      at = r[1];
    });
    return out + escape(text.slice(at));
  }

  document.addEventListener('DOMContentLoaded', function () {
    var root = document.body.dataset.root || '';
    var layer = document.querySelector('.search');
    var input = layer.querySelector('input');
    var list = layer.querySelector('.search-results');
    var chosen = 0, shown = [];

    function open() {
      layer.hidden = false;
      input.focus();
      input.select();
      load(root).then(function () { if (input.value) run(); else hello(); });
      if (!input.value) hello();
    }
    function close() { layer.hidden = true; }
    function hello() {
      list.innerHTML = '<div class="search-empty">Type what you want to do, in your own words. Try:<br>' +
        TRY.map(function (t) { return '<button type="button">' + escape(t) + '</button>'; }).join('') + '</div>';
      list.querySelectorAll('button').forEach(function (b) {
        b.addEventListener('click', function () { input.value = b.textContent; run(); input.focus(); });
      });
      shown = [];
    }
    function run() {
      var typed = input.value.trim();
      if (!typed) { hello(); return; }
      load(root).then(function (m) {
        if (input.value.trim() !== typed) return;
        var hits = m.index.search(typed).slice(0, 40);
        var order = ['Pages', 'Settings', 'Commands', 'Keys'];
        var groups = {};
        hits.forEach(function (h) {
          var e = m.index.entries[h.entry];
          (groups[GROUPS[e.kind]] = groups[GROUPS[e.kind]] || []).push(h);
        });
        // The group of the best hit first, then the others in their usual order.
        if (hits.length) {
          var first = GROUPS[m.index.entries[hits[0].entry].kind];
          order = [first].concat(order.filter(function (g) { return g !== first; }));
        }
        shown = [];
        var out = '';
        order.forEach(function (g) {
          if (!groups[g]) return;
          out += '<div class="result-group">' + g + '</div>';
          groups[g].slice(0, g === 'Commands' ? 6 : 8).forEach(function (h) {
            var e = m.index.entries[h.entry];
            var said = h.word !== null && e.words[h.word] ? e.words[h.word] : e.detail;
            out += '<a class="result" role="option" href="' + root + e.url + '" data-n="' + shown.length + '">' +
              '<span class="kind"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">' + KINDS[e.kind] + '</svg></span>' +
              '<span class="what"><strong>' + marked(e.title, typed) + (h.near ? '' : '<span class="far">nearby</span>') + '</strong>' +
              '<span class="place">' + escape(e.place) + '</span>' +
              (said ? '<span class="said">' + marked(said, typed) + '</span>' : '') + '</span></a>';
            shown.push(e);
          });
        });
        list.innerHTML = out || '<div class="search-empty">Nothing found for “' + escape(typed) + '”. Try other words.</div>';
        choose(0);
      });
    }
    function choose(n) {
      var all = list.querySelectorAll('.result');
      if (!all.length) return;
      chosen = (n + all.length) % all.length;
      all.forEach(function (a, i) { a.setAttribute('aria-selected', String(i === chosen)); });
      all[chosen].scrollIntoView({ block: 'nearest' });
    }

    document.querySelectorAll('.search-button, .top-search').forEach(function (b) { b.addEventListener('click', open); });
    layer.addEventListener('click', function (e) { if (e.target === layer) close(); });
    list.addEventListener('click', function (e) { if (e.target.closest('.result')) close(); });
    var timer;
    input.addEventListener('input', function () { clearTimeout(timer); timer = setTimeout(run, 60); });
    input.addEventListener('keydown', function (e) {
      if (e.key === 'ArrowDown') { choose(chosen + 1); e.preventDefault(); }
      else if (e.key === 'ArrowUp') { choose(chosen - 1); e.preventDefault(); }
      else if (e.key === 'Enter') {
        var a = list.querySelectorAll('.result')[chosen];
        if (a) { close(); location.href = a.href; }
        e.preventDefault();
      }
    });
    document.addEventListener('keydown', function (e) {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); layer.hidden ? open() : close(); }
      else if (e.key === '/' && layer.hidden && !/input|textarea/i.test(document.activeElement.tagName)) { e.preventDefault(); open(); }
      else if (e.key === 'Escape' && !layer.hidden) close();
    });
    // Start reading the table while the reader looks at the page.
    if (window.requestIdleCallback) requestIdleCallback(function () { load(root); }, { timeout: 4000 });
    else setTimeout(function () { load(root); }, 1500);
  });
})();
