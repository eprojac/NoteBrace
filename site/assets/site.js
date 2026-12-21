// The parts of the manual that move: colours, the system whose keys show, the menu on small screens, copying code,
// larger pictures, where on the page one is, and the tabs of the key schemes. The search is in search.js.
(function () {
  'use strict';
  var html = document.documentElement;
  var dark = matchMedia('(prefers-color-scheme: dark)');

  function theme(choice) {
    html.dataset.choice = choice;
    html.dataset.theme = choice === 'system' ? (dark.matches ? 'dark' : 'light') : choice;
    localStorage.setItem('nb-theme', choice);
    document.querySelectorAll('.themes button').forEach(function (b) {
      b.setAttribute('aria-checked', String(b.dataset.choice === choice));
    });
  }
  dark.addEventListener('change', function () { if (html.dataset.choice === 'system') theme('system'); });

  function system(name) {
    html.dataset.system = name;
    localStorage.setItem('nb-system', name);
    document.querySelectorAll('.systems button').forEach(function (b) {
      b.setAttribute('aria-checked', String(b.dataset.system === name));
    });
    showScheme();
  }

  function showScheme() {
    var chosen = document.querySelector('.scheme-tabs [aria-selected="true"]');
    if (!chosen) return;
    document.querySelectorAll('.scheme-keys').forEach(function (k) {
      k.hidden = k.dataset.scheme !== chosen.dataset.scheme;
    });
  }

  document.addEventListener('DOMContentLoaded', function () {
    theme(html.dataset.choice || 'system');
    system(html.dataset.system || 'mac');
    document.querySelectorAll('.themes button').forEach(function (b) {
      b.addEventListener('click', function () { theme(b.dataset.choice); });
    });
    document.querySelectorAll('.systems button').forEach(function (b) {
      b.addEventListener('click', function () { system(b.dataset.system); });
    });

    var menu = document.querySelector('.menu-button');
    menu.addEventListener('click', function () {
      var open = document.body.classList.toggle('open');
      menu.setAttribute('aria-expanded', String(open));
    });
    document.querySelector('.panel').addEventListener('click', function () { document.body.classList.remove('open'); });

    document.querySelectorAll('.copy').forEach(function (button) {
      button.addEventListener('click', function () {
        var code = button.parentElement.querySelector('code').innerText;
        navigator.clipboard.writeText(code).then(function () {
          button.classList.add('done');
          setTimeout(function () { button.classList.remove('done'); }, 1200);
        });
      });
    });

    var box = document.querySelector('.lightbox');
    document.querySelectorAll('.shot .zoom').forEach(function (button) {
      button.addEventListener('click', function () {
        var shown = Array.prototype.find.call(button.querySelectorAll('img'), function (i) { return i.offsetParent !== null; });
        box.querySelector('img').src = shown.currentSrc || shown.src;
        box.querySelector('img').alt = shown.alt;
        box.hidden = false;
      });
    });
    box.addEventListener('click', function () { box.hidden = true; });
    document.addEventListener('keydown', function (e) { if (e.key === 'Escape') box.hidden = true; });

    document.querySelectorAll('.scheme-tabs button').forEach(function (b) {
      b.addEventListener('click', function () {
        document.querySelectorAll('.scheme-tabs button').forEach(function (o) { o.setAttribute('aria-selected', String(o === b)); });
        showScheme();
      });
    });
    showScheme();

    // Where on the page one is: the last heading above the top third of the window.
    var links = Array.prototype.slice.call(document.querySelectorAll('.toc a'));
    var heads = links.map(function (a) { return document.getElementById(a.getAttribute('href').slice(1)); });
    function spy() {
      var at = 0;
      heads.forEach(function (h, i) { if (h && h.getBoundingClientRect().top < innerHeight / 3) at = i; });
      links.forEach(function (a, i) { a.classList.toggle('on', i === at); });
    }
    if (links.length) {
      addEventListener('scroll', spy, { passive: true });
      spy();
    }
  });
})();
