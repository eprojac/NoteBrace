//! Files shown as bytes: those that are no text, and any other when the user asks for it. Bytes are
//! only looked at; nothing here writes to a file.

mod act;
mod find;
mod view;

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use notebrace_bytes::known::{HEAD, Known, known};
use notebrace_bytes::overview::{Part, sum_up};
use notebrace_bytes::search::{Needle, Sought};
use notebrace_bytes::strings::{Piece, Readable, list};
use notebrace_bytes::{Job, Source};
use notebrace_files::{Encoding, LineEnding, Loaded};
use notebrace_search::Wake;
use notebrace_syntax::LangId;
use notebrace_text::{History, Selections};

use crate::document::{DocId, DocKind, Document};
use crate::secrets::Place;
use crate::session::Session;
use crate::view::{Reveal, ViewId};

pub use act::{COPIED, size};
pub use notebrace_bytes as raw;
pub use view::{BytesView, Columns, Selected, Shown, parse_offset};

/// Readable parts listed in one go, and the most there are in the list.
const LISTED_AT_ONCE: usize = 10_000;
const LISTED: usize = 500_000;
/// Only so much of a file is read or written in its encoding to find the same place in both.
const PLACED: usize = 8_000_000;

/// The bytes of a file, and what was found out about them so far.
pub struct Bytes {
    pub source: Arc<Source>,
    /// The type of file it starts like.
    pub known: Option<Known>,
    /// What is in each part of the file, as far as it was read.
    pub parts: Vec<Part>,
    summing: Option<Job<Vec<Part>>>,
    /// The readable parts, as far as they were listed.
    pub strings: Vec<Readable>,
    listing: Option<Job<Piece>>,
    /// Where the list goes on. `None` when it is whole.
    more_from: Option<u64>,
    search: Search,
}

/// What Find does in these bytes.
#[derive(Default)]
struct Search {
    needle: Option<Needle>,
    /// All matches from the start of the file on, as far as they were counted.
    found: Vec<Range<u64>>,
    counting: Option<Job<Vec<Range<u64>>>>,
    seeking: Option<Seeking>,
    /// Where typing starts to search from, and where Escape goes back to.
    origin: Option<u64>,
    /// The match that was found last.
    last: Option<Range<u64>>,
}

struct Seeking {
    view: ViewId,
    forward: bool,
    /// While typing, the caret goes back when there is no match.
    typing: bool,
    job: Job<Sought>,
}

impl Bytes {
    fn new(source: Source) -> Self {
        Self {
            known: known(&source.bytes(0..HEAD as u64)),
            source: Arc::new(source),
            parts: Vec::new(),
            summing: None,
            strings: Vec::new(),
            listing: None,
            more_from: Some(0),
            search: Search::default(),
        }
    }

    pub fn len(&self) -> u64 {
        self.source.len()
    }

    pub fn is_empty(&self) -> bool {
        self.source.is_empty()
    }

    pub fn is_picture(&self) -> bool {
        self.known.is_some_and(|k| k.picture)
    }

    /// How much of the file the picture of the whole was made from, from 0 to 1, while that goes on.
    pub fn summed(&self) -> Option<f32> {
        self.summing.as_ref().map(|job| job.bytes_read() as f32 / self.len().max(1) as f32)
    }

    /// Whether more readable parts are being looked for.
    pub fn is_listing(&self) -> bool {
        self.listing.is_some()
    }

    /// Whether there may be more readable parts than are listed so far.
    pub fn has_more_strings(&self) -> bool {
        self.more_from.is_some()
    }

    /// Whether the list of readable parts ends before the file does.
    pub fn is_cut(&self) -> bool {
        self.more_from.is_some() && self.strings.len() >= LISTED
    }

    /// The readable part at `at`, or the last one before it.
    pub fn string_at(&self, at: u64) -> Option<usize> {
        self.strings.partition_point(|s| s.at <= at).checked_sub(1)
    }

    fn sum_up(&mut self, wake: &Wake) {
        if self.summing.is_none() && self.parts.is_empty() && !self.is_empty() {
            self.summing = Some(sum_up(self.source.clone(), wake.clone()));
        }
        if let Some(job) = &mut self.summing {
            self.parts.extend(std::iter::from_fn(|| job.take()).flatten());
        }
        self.summing.take_if(|job| job.is_done());
    }

    /// Lists readable parts until there are `wanted`.
    fn list(&mut self, wanted: usize, wake: &Wake) {
        if let Some(job) = &mut self.listing {
            for piece in std::iter::from_fn(|| job.take()) {
                match piece {
                    Piece::Found(more) => self.strings.extend(more),
                    Piece::Pause(at) => self.more_from = Some(at),
                }
            }
            self.listing.take_if(|job| job.is_done());
        }
        if self.listing.is_none()
            && self.strings.len() < wanted.min(LISTED)
            && let Some(from) = self.more_from.take()
        {
            self.listing = Some(list(self.source.clone(), from, LISTED_AT_ONCE, wake.clone()));
        }
    }
}

impl Session {
    /// The bytes side of a tab, when it shows bytes.
    pub fn bytes(&self, id: ViewId) -> Option<(&BytesView, &Bytes)> {
        let (view, doc) = self.pair(id)?;
        Some((view.bytes.as_ref()?, doc.bytes.as_ref()?))
    }

    pub fn bytes_mut(&mut self, id: ViewId) -> Option<(&mut BytesView, &mut Bytes)> {
        let (view, doc) = self.pair_mut(id)?;
        Some((view.bytes.as_mut()?, doc.bytes.as_mut()?))
    }

    pub fn shows_bytes(&self, id: ViewId) -> bool {
        self.bytes(id).is_some()
    }

    /// Opens a file as bytes, without reading more than its start.
    pub(crate) fn load_bytes(&mut self, path: &Path) -> Result<DocId, String> {
        let bytes = open(path)?;
        let id = self.new_doc(DocKind::File, "", LangId::PLAIN);
        self.change_doc(id, |doc| {
            doc.path = Some(path.to_path_buf());
            doc.be_bytes(bytes);
        });
        Ok(id)
    }

    /// The bytes side of a new tab for `doc`.
    pub(crate) fn new_bytes_view(&self, doc: DocId) -> Option<BytesView> {
        let bytes = self.docs.get(&doc).filter(|d| d.binary)?.bytes.as_ref()?;
        let shown = if bytes.is_picture() { Shown::Picture } else { Shown::Hex };
        Some(BytesView { shown, columns: self.columns, ..BytesView::default() })
    }

    /// Shows the file of `id` as the bytes it has on the disk.
    pub fn show_as_bytes(&mut self, id: ViewId) -> Result<(), String> {
        let columns = self.columns;
        let (view, doc) = self.pair_mut(id).ok_or("no file is open")?;
        let path = doc.path.clone().ok_or("This text has no file yet. Save it, then its bytes can be shown.")?;
        if doc.bytes.as_ref().is_none_or(|b| !b.source.is_current()) {
            doc.bytes = Some(open(&path)?);
        }
        let mut bytes = BytesView { columns, ..BytesView::default() };
        bytes.put(doc.byte_at(view.sels.newest().head), false);
        bytes.clamp(doc.bytes.as_ref().map_or(0, Bytes::len));
        view.bytes = Some(bytes);
        view.reveal = Some(Reveal::Centre);
        (view.scroll_row, view.scroll_x) = (0.0, 0.0);
        if doc.is_dirty() {
            self.say("These are the bytes of the file on the disk. Your unsaved changes are not in it yet");
        }
        self.changes += 1;
        Ok(())
    }

    /// Shows the file of `id` as text, whatever it holds.
    pub fn show_as_text(&mut self, id: ViewId) -> Result<(), String> {
        let (view, doc) = self.pair(id).ok_or("no file is open")?;
        let at = view.bytes.map_or(0, |b| b.head);
        if doc.binary {
            let (doc, path) = (doc.id, doc.path.clone().ok_or("no file is open")?);
            let loaded = notebrace_files::load(&path, None).map_err(|e| e.to_string())?;
            // The encoding is guessed for bytes too.
            let (encoding, binary) = (loaded.encoding.clone(), loaded.binary);
            self.fill(doc, &path, Loaded { binary: false, ..loaded }, binary)?;
            self.say(format!("Shown as {} text", encoding.name()));
        }
        let Some((view, doc)) = self.pair_mut(id) else { return Ok(()) };
        view.bytes = None;
        let at = doc.text_at(at);
        self.jump_to(id, Selections::caret(at));
        self.drop_unused_bytes();
        self.changes += 1;
        Ok(())
    }

    /// The file of an open text holds something else than text now.
    pub(crate) fn turn_into_bytes(&mut self, id: DocId, path: &Path) -> Result<(), String> {
        let bytes = open(path)?;
        self.change_doc(id, |doc| doc.be_bytes(bytes));
        let view = self.new_bytes_view(id);
        self.views.values_mut().filter(|v| v.doc == id).for_each(|v| v.bytes = v.bytes.or(view));
        Ok(())
    }

    /// Shows bytes as they were shown before the tab was closed, or the app.
    pub(crate) fn show_bytes_again(&mut self, id: ViewId, kept: BytesView) {
        let Some((view, doc)) = self.pair_mut(id) else { return };
        if doc.bytes.is_none() {
            doc.bytes = doc.path.as_deref().and_then(|p| open(p).ok());
        }
        // Without its file a text shows as text.
        view.bytes = doc.bytes.as_ref().map(|bytes| {
            let shown = if kept.shown == Shown::Picture && !bytes.is_picture() { Shown::Hex } else { kept.shown };
            BytesView { shown, ..kept }.checked(bytes.len())
        });
    }

    /// A place in the text of `id` is about to be shown. False when there is no text, only bytes.
    pub(crate) fn leave_bytes(&mut self, id: ViewId) -> bool {
        let Some((view, doc)) = self.pair_mut(id) else { return false };
        if !doc.binary {
            view.bytes = None;
        }
        !doc.binary
    }

    /// Every tab of `id` shows its text.
    pub(crate) fn all_to_text(&mut self, id: DocId) {
        self.views.values_mut().filter(|v| v.doc == id).for_each(|v| v.bytes = None);
        self.drop_unused_bytes();
    }

    /// Lets go of the bytes of texts that no tab shows as bytes any more.
    pub(crate) fn drop_unused_bytes(&mut self) {
        let views = &self.views;
        let unused = |d: &&mut Document| !d.binary && !views.values().any(|v| v.doc == d.id && v.bytes.is_some());
        self.docs.values_mut().filter(unused).for_each(|doc| doc.bytes = None);
    }

    /// Reads the bytes of `doc` anew when its file is another version now. True when something is
    /// different.
    pub(crate) fn follow_bytes(&mut self, id: DocId) -> bool {
        let Some(doc) = self.docs.get_mut(&id) else { return false };
        let (Some(path), Some(bytes)) = (doc.path.clone(), &doc.bytes) else { return false };
        let same = bytes.source.path() == path && bytes.source.is_current();
        let new = if same { None } else { open(&path).ok() };
        // What became of a text is found out where its file is read.
        let gone = doc.binary && !same && new.is_none() && !path.exists();
        let was_gone = doc.missing;
        if doc.binary {
            doc.missing = gone;
        }
        let Some(bytes) = new else { return doc.missing != was_gone };
        let len = bytes.len();
        let picture = bytes.is_picture();
        doc.bytes = Some(bytes);
        for view in self.views.values_mut().filter(|v| v.doc == id) {
            if let Some(b) = &mut view.bytes {
                b.clamp(len);
                b.shown = if b.shown == Shown::Picture && !picture { Shown::Hex } else { b.shown };
            }
        }
        self.changes += 1;
        true
    }

    /// Picks up what was found out about the bytes `id` shows, and starts finding out what it needs.
    /// The window calls this before it draws them.
    pub fn sync_bytes(&mut self, id: ViewId) {
        if self.hides_bytes(id) {
            return;
        }
        let wake = self.wake.clone();
        self.refresh_found(id);
        let Some((view, doc)) = self.pair_mut(id) else { return };
        let (Some(shown), Some(bytes)) = (view.bytes.map(|b| b.shown), &mut doc.bytes) else { return };
        match shown {
            Shown::Text => bytes.list(view.scroll_row as usize + 4 * view.rows + 1000, &wake),
            Shown::Map => bytes.sum_up(&wake),
            _ => {}
        }
    }

    /// Whether the bytes of `id` must not show now: secrets are hidden, and the file is made of them or
    /// has some.
    pub fn hides_bytes(&mut self, id: ViewId) -> bool {
        let Some(doc) = self.doc_of(id).filter(|d| d.bytes.is_some()) else { return false };
        if !self.hides_secrets(&doc.settings) {
            return false;
        }
        let place = doc.place();
        // With another version on the disk than the one that was read, nobody knows what is in it.
        if matches!(place, Place::Env | Place::Key) || doc.changed_on_disk {
            return true;
        }
        if doc.binary || doc.is_large() {
            // A large text is too much to look through for this.
            return !doc.binary;
        }
        // What is on the disk counts, not what was typed since.
        let (id, look, rev) = (doc.id, self.look(doc), doc.saved.rev());
        if let Some((_, _, hidden)) = doc.veil.as_ref().filter(|(l, r, _)| *l == look && *r == rev) {
            return *hidden;
        }
        let text = doc.saved.text();
        let hidden = look.blanked(&text) != *text;
        self.change_doc(id, |doc| doc.veil = Some((look, rev, hidden)));
        hidden
    }
}

fn open(path: &Path) -> Result<Bytes, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Source::open(path).map(Bytes::new).map_err(|e| format!("{name}: {}", notebrace_files::FileError::from(e)))
}

impl Document {
    /// From now on this is a file that is no text.
    pub(crate) fn be_bytes(&mut self, bytes: Bytes) {
        self.bytes = Some(bytes);
        (self.binary, self.read_only, self.lossy, self.as_text) = (true, true, false, false);
        self.stamp = None;
    }

    /// The text of a file that showed as bytes was just put into the buffer, which was empty until then.
    /// Undo must not bring the empty buffer back: saving that would empty the file. It goes to the text
    /// from before the bytes, if there was one.
    pub(crate) fn forget_emptiness(&mut self) {
        match self.history.undo_depth().checked_sub(2) {
            Some(before) => self.history.join_since(before),
            None => self.history = History::new(),
        }
    }

    /// Whether an offset in the text is the same one in the file.
    fn is_plain(&self) -> bool {
        self.encoding == Encoding::UTF8 && self.line_ending == LineEnding::Unix && !self.lossy
    }

    /// Where the text at `offset` is in the file, or close to it.
    fn byte_at(&self, offset: usize) -> u64 {
        if self.is_plain() || offset > PLACED {
            return offset as u64;
        }
        let before = self.buffer.slice_cow(0..self.buffer.clamp(offset));
        notebrace_files::encode(&before, &self.encoding, self.line_ending).map_or(offset as u64, |b| b.len() as u64)
    }

    /// Where the byte at `at` is in the text, or close to it.
    fn text_at(&self, at: u64) -> usize {
        let place = usize::try_from(at).unwrap_or(usize::MAX);
        let source = self.bytes.as_ref().map(|b| &b.source).filter(|_| !self.is_plain() && place <= PLACED);
        let offset = source.map_or(place, |s| notebrace_files::decode(s.bytes(0..at), Some(&self.encoding)).text.len());
        self.buffer.snap(offset.min(self.buffer.len()))
    }
}
