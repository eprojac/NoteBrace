// The live demo on the first page: NoteBrace itself, from editor/ of the site, with the example of
// demo/files.json. It starts when it comes into view, unless the browser asks to save data: then on a click.
// Until it runs, a picture of the app stands in its place.

const section = document.querySelector('.demo');
// demo.js is at the top of the site, beside editor/ and demo/.
const at = (path) => new URL(path, import.meta.url).href;
const box = section.querySelector('.demo-box');
const wait = section.querySelector('.demo-wait');
const progress = section.querySelector('.demo-progress');
const startButton = section.querySelector('.demo-start');
const chips = [...section.querySelectorAll('.demo-files button')];
const actions = [...section.querySelectorAll('.demo-actions button')];
const html = document.documentElement;

let editor = null;
let starting = null;

const say = (text) => { progress.textContent = text; };
const megabytes = (bytes) => `${(bytes / 1e6).toFixed(1)} MB`;
// The browser counts the bytes after it unpacked them, so the share is of the unpacked size.
const unpacked = Number(section.dataset.unpacked) || 0;
const share = (loaded) => (unpacked ? `${Math.min(99, Math.floor((100 * loaded) / unpacked))} %` : '');
// The site's colours, and the schemes of the app that go with them.
const theme = () => (html.dataset.theme === 'dark' ? 'Clay Dark' : 'Clay Light');

function start() {
  starting ??= run().catch((error) => {
    say(`The editor could not start: ${error.message ?? error}`);
    startButton.hidden = false;
    starting = null;
  });
  return starting;
}

async function run() {
  startButton.hidden = true;
  say('Loading the editor…');
  let nb;
  try {
    nb = await import(at('editor/index.js'));
  } catch {
    say('The live editor is not part of this build of the manual.');
    return;
  }
  const files = fetch(at('demo/files.json')).then((r) => r.json());
  await nb.preload({ onProgress: (loaded) => say(`Loading the editor… ${share(loaded)}`) });
  say('Starting…');
  nb.workspace.writeFiles(await files);
  editor = await nb.create(box, {
    folder: section.dataset.root,
    path: section.dataset.start,
    // On a phone the text needs the width: the buttons above stand in for the side bar.
    settings: { theme: theme(), side_bar: box.clientWidth >= 560, side_bar_width: 170, minimap: false },
  });
  wait.remove();
  section.classList.add('running');
  actions.forEach((b) => { b.disabled = false; });
  if (!nb.workspace.canWriteToDisk) section.querySelector('[data-do="folder"]').title = 'This browser reads a folder, and what you save stays in the page';
  editor.onDidChangeTab(({ path }) => chips.forEach((c) => c.setAttribute('aria-pressed', String(c.dataset.path === path))));
  new MutationObserver(() => editor.updateOptions({ settings: { theme: theme() } })).observe(html, { attributes: true, attributeFilter: ['data-theme'] });
  section.dataset.version = nb.version();
}

chips.forEach((chip) => chip.addEventListener('click', async () => {
  await start();
  editor?.open(chip.dataset.path);
  editor?.focus();
}));

const work = {
  beautify: () => editor.format(),
  find: () => editor.run('find.show', { panel: 'files' }),
  folder: async () => {
    const nb = await import(at('editor/index.js'));
    const path = await nb.workspace.openLocalFolder();
    if (path) editor.openFolder(path, { add: true });
  },
  full: () => (document.fullscreenElement ? document.exitFullscreen() : section.requestFullscreen?.()),
};
actions.forEach((button) => button.addEventListener('click', async () => {
  if (!editor) return;
  try {
    await work[button.dataset.do]();
  } finally {
    // The keys go to the editor: to its text, or to the panel that just opened.
    if (button.dataset.do === 'find') editor.canvas.focus();
    else if (button.dataset.do !== 'full') editor.focus();
  }
}));

startButton.addEventListener('click', start);
const saving = navigator.connection && (navigator.connection.saveData || /(^|-)2g|3g/.test(navigator.connection.effectiveType ?? ''));
if (saving) {
  say(section.dataset.download ? `About ${megabytes(Number(section.dataset.download))} to download.` : '');
} else {
  startButton.hidden = true;
  const seen = new IntersectionObserver((entries) => {
    if (entries.some((e) => e.isIntersecting)) {
      seen.disconnect();
      start();
    }
  }, { rootMargin: '200px' });
  seen.observe(section);
}
