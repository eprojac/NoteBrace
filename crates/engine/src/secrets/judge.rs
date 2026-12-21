//! Which parts of a text are secret, line by line from the top. A value need not stand on the line of
//! its name, so what a line leaves open goes with the reading, like the state of colours.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::names::{self, Name, Says};
use super::{Known, Place};

/// What the lines before leave open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    Plain,
    /// A name at the end of its line: the next text is the value.
    Next { says: Says },
    /// What stands further right than some place belongs to a name.
    Below(Under),
    /// Every line further right than this is the value, of a name `under` another.
    Block { indent: u32, under: Option<Under> },
    /// In a quoted value. `comment`: which is commented out.
    Quote { mark: char, wide: bool, comment: bool },
    /// In a list of quoted values up to this bracket.
    List { close: char },
    /// In the text of `<password>`.
    Tag,
    /// The value of `name: DB_PASSWORD` comes within so many lines.
    Pair { left: u8, says: Says },
    /// Between the first and the last line of a private key.
    Key,
    /// In the text of `<<EOF`, up to a line with one word in capitals.
    Here,
    /// In a table whose head names secrets: the cells that are, as bits, how many cells a row has, and what
    /// stands between them.
    Column { secret: u64, cells: u8, sep: u8 },
}

/// What stands further right than `indent` belongs to a name: the value, a list of them, or names with
/// values. `many`: whatever those are called, which `says` what they are. `names`: there were some, so
/// that a list is of something else. `keyed`: a `key` among them is a secret, as below `jwt:`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Under {
    indent: u32,
    many: bool,
    names: bool,
    says: Says,
    keyed: bool,
}

/// How many lines there may be from a `name: DB_PASSWORD` to its `value:`.
const PAIR: u8 = 12;

/// A word begins and ends next to what is not an ASCII letter, digit or `_`. Where it had to be a letter
/// of any language, the fast way of searching gave up on long lines, and every line took fifty times as
/// long. Next to a letter such as `é` a secret is now found where it was not before, never the other way.
fn pattern(text: &str) -> Option<Regex> {
    Regex::new(&text.replace(r"\b", r"(?-u:\b)")).ok()
}

/// Somewhere in the line there may be the name of a secret.
static HINT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        "(?i)pass|pwd|pw|secret|token|key|auth|cred|mnemonic|phrase|seed|salt|cookie|jwt|dsn|webhook|otp|pin|signature|bearer|private|login|basic\
        |[_-](?:pat|sk|iv)|identified|curl|mysql|mariadb|redis|docker|podman|mongo|smb|sqlplus|sqlcmd|ldap|vault|zip|7z|openssl\
        |net user|config:set|PDO|getConnection|WiFi|hmac|psk|sudo -S|http .*-a ",
    )
});
static NAME: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"-{0,2}[\pL_][\w.\-]*"));
/// What stands between a name and its value.
static SIGN: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r#"^(?:\\?["'`\])]|\*|\[\w*\]){0,4}[ \t]*(\|\|=|\?\?=|=>|:=|<-|[=!]={1,2}|\?=|=|:|,|\(|\|\||\?\?|or\b)\*{0,2}[ \t]*"#));
/// The type of a variable, between its name and what it is set to.
static TYPE: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"^[\w<>\[\]&'|?:.\s]{1,60}=\s*"));
/// What makes a secret of a text in a program.
static MADE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(r"^(?:new +\w+|Some|[A-Z]\w*(?:::|\.)(?:from|new|of)|Buffer\.from|atob|b64decode|bytes|str|(?:\w+\.)*GetBytes|\[\]byte)\( *")
});
/// What looks like nothing but a secret. Where there is a group, only that is one.
static SURE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        \b(?P<token>(?:sk- | gl(?:pat|rt|dt|cbt|ptt|ft|soat)- | pypi- | GOCSPX- | dckr_pat_ | shp(?:at|ca|pa|ss)_ | hv[sb]\. | gsk_ | xai- | r8_
                | lin_api_ | figd_ | ntn_ | ATATT3x | whsec_ | xapp- | npm_ | hf_ )[A-Za-z0-9_\-+/=]{16,})
        | \b([spr]k_(?:live|test)_[A-Za-z0-9]{10,} | gh[pousr]_[A-Za-z0-9]{20,} | github_pat_[A-Za-z0-9_]{20,} | xox[a-z]-[A-Za-z0-9\-]{10,}
            | (?:AKIA|ASIA)[A-Z0-9]{16}\b | AIza[A-Za-z0-9_\-]{30,} | ya29\.[A-Za-z0-9_\-]{10,} | SG\.[A-Za-z0-9_\-]{16,}\.[A-Za-z0-9_\-]{16,}
            | dop_v1_[a-f0-9]{60,} | eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}(?:\.[A-Za-z0-9_\-]*)? | MII[A-Za-z0-9+/]{40,}={0,2}
            | AGE-SECRET-KEY-1[A-Z0-9]{20,} | [0-9]{8,10}:AA[A-Za-z0-9_\-]{30,})
        | hooks\.slack\.com/services/([A-Za-z0-9/]+)
        | discord(?:app)?\.com/api/webhooks/([\w\-/]+)
        | [?&;](?:sig|[Ss]ignature|X-(?:Amz|Goog)-Signature)=([^&\s"'`<>]+)
        | (?i:\bbearer)\s+(?P<bearer>[A-Za-z0-9_\-.=+/~]{8,})
        | (?i:authorization["']?\s*:\s*["']?(?:basic|bearer|token|digest|apikey))\s+([^\s"'`<]+)
        | -----BEGIN\ [A-Z\ ]*PRIVATE\ KEY-----([^"'`]+)
        "#,
    )
});
/// A password on a command line or in the words of a database, behind what says that it comes. Of
/// `login` and `colon` only what follows `name:` is one, of `percent` what follows `name%`, and of `slash`
/// what stands between `name/` and `@`.
static SAID: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        \b(?i:password|identified\s+(?:with\s+\S+\s+)?by)\s+(?i:password\s+)?(?P<text>['"])
        | \b(?:curl|https?)\b[^|;]*?\s(?:-u|--user|-a|--auth)[\ =]?\s*(?P<login>\S)
        | \bcurl\b[^|;]*?\s(?:-b|--cookie)[\ =]?\s*(?P<cookie>\S)
        | \becho\s+(?P<colon>\S)[^|;]*\|\s*(?:sudo\s+)?chpasswd\b
        | \becho\s+(?P<piped>\S)[^|;]*\|\s*(?:sudo\s+-S\b|(?:docker|podman)\s+login\b[^|;]*--password-stdin)
        | \b(?:smbclient|rpcclient)\b[^|;]*?\s-U\s*(?P<percent>\S)
        | \bsqlplus\s+(?P<slash>[^\s/-])
        | (?: \b(?:mysql|mysqldump|mysqladmin|mariadb|mariadb-dump)\b[^|;]*?[\s"']-p
            | \b(?:sshpass|(?:docker|podman)\s+login\b[^|;]*?)\s-p\s*
            | \b(?:mongo|mongosh|mongodump|mongorestore|mongoexport|mongoimport|az\s+login)\b[^|;]*?\s(?:-p|--password)\s+
            | \bsqlcmd\b[^|;]*?\s-P\s*
            | \bldap\w+\b[^|;]*?\s-w\s+
            | \bredis-cli\b[^|;]*?\s-a\s+
            | \b(?:zip|unzip)\b[^|;]*?\s-P\s*
            | \b7za?\b[^|;]*?\s-p
            | \bssh-keygen\b[^|;]*?\s-N\s*
            | \bopenssl\b[^|;]*?\s(?:-k\s+|-pass(?:in|out)?\s+pass:)
            | \bvault\s+login\s+
            | \bhtpasswd\s+-\w*b\w*\s+\S+\s+\S+\s+
            | \bgh\s+secret\s+set\b[^|;]*?\s(?:-b|--body)[\s=]
            | \bnet\s+user\s+\S+\s+
            | ^\s*(?:requirepass|masterauth)\s+ )(?P<word>\S)
        "#,
    )
});
/// A line of a key and nothing else.
static PACKED: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r#"^\s*["'`]?([A-Za-z0-9+/]{60,}={0,2})(?:\\n)?["'`]?\s*[,+\\]?\s*$"#));
/// The words that stand for a key of a wallet: always 12, 15, 18, 21 or 24.
static WORDS: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"\b[a-z]{3,8}(?: [a-z]{3,8}){11,23}\b"));
/// Letters and digits without any order, as in an `.env` file under any name.
static RANDOM: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r#"^[A-Za-z0-9_+/=.\-]{20,}$"#));
/// Versions, also in the way packages are asked for.
static VERSION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r"^(?:[~^<>=v ]*[0-9]+(?:\.[0-9x*]+)+(?:[-+. ].*)?|[~^<>=]+ ?[0-9].*|[0-9]{1,3}|\*|latest|(?:workspace|npm|file|link|git\+\w+|https?):.*)$",
    )
});
/// What a program or a template fills in. `@name` is filled in, and `@Plum2024` is a password.
static FILLED: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"^(?:%[sdv]|%\(\w+\)s|\?|[:@](?:[A-Za-z_]+|[0-9]{1,2}))$"));
static TYPED: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"^(?:[A-Z]\w*<.*>|[uif](?:8|16|32|64|128|size));?$"));
static REFERENCE: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"^(?:\$?\{.*\}|\$\w+|\$\(\w+\)|%[sdv])$"));
/// Not a secret but where it is.
static ELSEWHERE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r"^(?:process\.env|os\.(?:environ|getenv)|getenv\(|env[(.]|var\.|local\.|data\.|module\.|secrets\.|!(?:Ref|GetAtt|ImportValue|Sub|secret|env|vault|include|reference)\b)",
    )
});
/// What a program takes when a value is missing. It ends with the quote.
static FALLBACK: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r#"^[^;]*?(?:\|\||\?\?|\?:|\bor\b|\b(?:getenv|get|env|fetch|config)\([^()]*,\s*(?:default\s*=)?)\s*["'`]"#));
/// Calls with a password or a key as their first, second or third argument.
static CALLS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r"(?x)
        (?: \b(?P<first>cookieParser|SecretKeySpec|SymmetricSecurityKey|hmacShaKeyFor|hmac\.new|bearer_auth|WithAuthToken)
        | \b(?P<second>SetBasicAuth|basic_auth|HTTPBasicAuth|HTTPDigestAuth|NetworkCredential|UsernamePasswordCredentials|PasswordAuthentication|login
            |WiFi\.begin|jwt\.(?:sign|verify|encode|decode)|createHmac|auth\s*=\s*)
        | \b(?P<third>mysqli_connect|mysqli|PDO|getConnection|ftp_login) )\s*\(",
    )
});
/// Commands that keep all values they are given as secrets.
static KEEPS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(r"\b(?:kubectl\s+create\s+secret|(?:fly|flyctl)\s+secrets\s+(?:set|import)|(?:heroku|dokku)\s+config:set|doppler\s+secrets\s+set)\b")
});
/// A command of PowerShell, which is no value.
static CMDLET: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"^[A-Z][A-Za-z]+-[A-Z][A-Za-z]+\b"));
/// A tag, its name and its attributes.
static TAG: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r#"<([\w:.\-]+)((?:\s+[\w:.\-]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*/?>"#));
static ATTRIBUTE: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r#"\s(?:name|key)\s*=\s*["']([^"']*)"#));
/// A name with its value that comes after another value: `password: x, user: y`.
static ANOTHER: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r#"(?:[,;|]\s*|\s+)(?:--?|["'])?[A-Za-z_][\w.\-]*["']?(?:=|:\s)"#));

/// How a file of secrets or any other text is read.
#[derive(Clone, Copy)]
pub struct Judge<'a> {
    pub place: Place,
    pub known: &'a Known,
    /// In a file made for secrets every value is one, whatever its name.
    pub every: bool,
}

impl Judge<'_> {
    /// The secrets of `line`, from the left, and what it leaves open.
    pub fn read(&self, line: &str, before: State) -> (Vec<Range<usize>>, State) {
        if line.trim_start().is_empty() {
            // An empty line ends a table.
            return (Vec::new(), if matches!(before, State::Column { .. }) { State::Plain } else { before });
        }
        let every = self.every && self.place == Place::Env;
        let mut on = Reading { line, place: self.place, every, found: Vec::new(), next: State::Plain, pair: None, keyed: false };
        if self.place == Place::Key {
            if !line.trim_start().starts_with("-----") {
                on.found.push(on.trimmed(0..line.len()));
            }
        } else if self.place != Place::Nameless {
            if let Some(from) = on.go_on(before) {
                if on.every { on.every_value(from) } else { on.by_name(from) }
            }
            on.packed();
        }
        if self.place == Place::Text
            && on.next == State::Plain
            && let Some(head) = table_head(line)
        {
            on.next = head;
        }
        on.sure();
        on.found.extend(self.known.in_line(line, self.place));
        if self.place != Place::Nameless
            && let Some(i) = line.rfind("-----BEGIN ")
            && line.get(i..).is_some_and(|key| KEYS.iter().any(|k| key.contains(k)) && !key.contains("-----END"))
        {
            on.next = State::Key;
        }
        (joined(on.found), on.next)
    }
}

impl Judge<'_> {
    /// What the first line of a text leaves open for lines far below it that are read without those
    /// between: the head of a table.
    pub fn start(&self, first: &str) -> State {
        if self.place == Place::Text { table_head(first).unwrap_or_default() } else { State::default() }
    }
}

/// Words before a name and its value that set the one to the other.
const SETTERS: &[&str] = &["setenv", "setx", "fastcgi_param", "uwsgi_param", "scgi_param", "proxy_set_header", "add_header", "more_set_headers"];

/// How the first line of a key ends.
const KEYS: &[&str] = &["PRIVATE KEY-----", "PRIVATE KEY BLOCK-----", "Static key V1-----"];

/// One stretch for those that touch or overlap, from the left.
pub(crate) fn joined(mut found: Vec<Range<usize>>) -> Vec<Range<usize>> {
    found.retain(|r| !r.is_empty());
    found.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for range in found {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

/// A text in quotes: what stands between them, and where the closing one ends.
struct Quoted {
    range: Range<usize>,
    mark: char,
    wide: bool,
    end: Option<usize>,
}

/// Where a value is, and what it leaves open.
struct Value {
    range: Range<usize>,
    /// The quotes it is in.
    quote: Option<char>,
    then: State,
}

impl Value {
    fn bare(range: Range<usize>) -> Value {
        Value { range, quote: None, then: State::Plain }
    }
}

/// Whether a place in a line is in quotes, asked from the left to the right.
#[derive(Default)]
struct Quotes {
    at: usize,
    open: Option<char>,
    last: Option<char>,
}

impl Quotes {
    fn at(&mut self, line: &str, to: usize) -> Option<char> {
        let mut rest = line.get(self.at..to).unwrap_or_default().chars();
        self.at = self.at.max(to);
        while let Some(c) = rest.next() {
            match (c, self.open) {
                ('\\', Some(_)) => drop(rest.next()),
                // The one of `don't` is no quote.
                ('\'', None) if self.last.is_some_and(char::is_alphanumeric) => {}
                ('"' | '\'' | '`', None) => self.open = Some(c),
                (c, Some(q)) if c == q => self.open = None,
                _ => {}
            }
            self.last = Some(c);
        }
        self.open
    }
}

/// Where the quote that closes a text is.
fn close_of(line: &str, from: usize, mark: char, wide: bool) -> Option<Range<usize>> {
    let len = if wide { 3 } else { 1 };
    let mut skip = false;
    for (i, c) in line.get(from..)?.char_indices() {
        let at = from + i;
        if skip {
            skip = false;
        } else if c == '\\' {
            skip = true;
        } else if c == mark && (!wide || line.get(at..at + len).is_some_and(|m| m.chars().all(|c| c == mark))) {
            // `'it''s'` of SQL and YAML, where two marks stand for one.
            if !wide && at > from && line.get(at + 1..).is_some_and(|rest| rest.starts_with(mark)) {
                skip = true;
                continue;
            }
            return Some(at..at + len);
        }
    }
    None
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Where the value of `name: value`, `"name" = value` or `export name=value` starts in `text`, and the
/// name. In a list a name needs a space behind its colon, as `a:b` is a text of its own there.
fn entry(text: &str, in_list: bool) -> Option<(Range<usize>, usize)> {
    let mut start = 0;
    while let Some(word) =
        ["- ", "export ", "set ", "setx ", "declare ", "-x ", "-gx "].iter().find(|w| text.get(start..).is_some_and(|t| t.starts_with(**w)))
    {
        start += word.len();
        start += text.get(start..)?.len() - text.get(start..)?.trim_start().len();
    }
    let rest = text.get(start..)?;
    let first = rest.chars().next()?;
    let (name, after) = if matches!(first, '"' | '\'') {
        let close = close_of(rest, 1, first, false)?;
        (1..close.start, close.end)
    } else {
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '"' | '\'' | '{' | '[' | '<' | ',')).unwrap_or(rest.len());
        let token = rest.get(..end)?;
        if let Some(i) = token.find(':').filter(|i| token.get(..*i).is_some_and(is_word))
            && (!in_list || i + 1 == token.len())
        {
            (0..i, i)
        } else {
            (0..end, end)
        }
    };
    let sign = rest.get(after..)?.trim_start();
    let len = ["=>", ":=", "+=", "?=", "=", ":"].iter().find(|s| sign.starts_with(**s)).map(|s| s.len())?;
    let value = sign.get(len..)?.trim_start();
    Some((start + name.start..start + name.end, text.len() - value.len()))
}

/// The name whose value is read.
#[derive(Clone, Copy)]
struct Named<'a> {
    text: &'a str,
    /// Where it stands in the line.
    start: usize,
    says: Says,
    many: bool,
    /// It is in quotes, as in JSON.
    quoted: bool,
}

struct Reading<'a> {
    line: &'a str,
    place: Place,
    every: bool,
    found: Vec<Range<usize>>,
    /// What this line leaves open.
    next: State,
    /// What `name: DB_PASSWORD` said about the value that is to come, and within how many lines.
    pair: Option<(Says, u8)>,
    /// In `"jwt": { "key": … }`, where a key is a secret.
    keyed: bool,
}

impl<'a> Reading<'a> {
    fn text(&self, range: Range<usize>) -> &'a str {
        self.line.get(range).unwrap_or_default()
    }

    fn rest(&self, at: usize) -> &'a str {
        self.line.get(at..).unwrap_or_default()
    }

    fn trimmed(&self, range: Range<usize>) -> Range<usize> {
        let text = self.text(range.clone());
        let start = range.start + text.len() - text.trim_start().len();
        start..start + text.trim().len()
    }

    /// The first text at or behind `at`.
    fn skip(&self, at: usize) -> usize {
        self.line.len() - self.rest(at).trim_start().len()
    }

    /// The words from `at` on.
    fn words(&self, at: usize) -> impl Iterator<Item = Range<usize>> {
        let mut from = at;
        std::iter::from_fn(move || {
            let start = self.skip(from);
            let len = self.rest(start).find(char::is_whitespace).unwrap_or(self.line.len() - start);
            from = start + len;
            (len > 0).then_some(start..from)
        })
    }

    /// From `at` to the comment behind it, or the end of the line.
    fn to_comment(&self, at: usize) -> Range<usize> {
        let rest = self.rest(at);
        let is_mark = |(i, _): &(usize, &str)| *i == 0 || rest.get(..*i).is_some_and(|before| before.ends_with([' ', '\t']));
        let end = rest.match_indices('#').find(is_mark).map_or(self.line.len(), |(i, _)| at + i);
        at..self.trimmed(at..end).end.max(at)
    }

    /// Goes on with what the line before left open. Returns where the rest of this one starts.
    fn go_on(&mut self, before: State) -> Option<usize> {
        let line = self.line;
        let whole = self.trimmed(0..line.len());
        let start = whole.start;
        match before {
            State::Plain => return Some(0),
            State::Key if line.contains("-----END") => return line.rfind("-----").map(|i| i + 5),
            State::Key if !is_of_key(line) => return Some(0),
            State::Block { indent, under } if start <= indent as usize => return under.map_or(Some(0), |under| self.below(start, under)),
            State::Here if is_end_word(self.text(whole.clone())) => return Some(whole.end),
            State::Key | State::Block { .. } | State::Here => self.found.push(whole),
            State::Quote { mark, wide, comment } => {
                let from = if comment { self.skip(line.strip_prefix('#').map_or(0, |l| line.len() - l.len())) } else { start };
                let close = close_of(line, from, mark, wide);
                self.found.push(from..close.as_ref().map_or(whole.end, |c| c.start));
                if let Some(close) = close {
                    return Some(close.end);
                }
            }
            State::Below(under) => return self.below(start, under),
            State::List { close } => return self.list(start, close, Named { text: "", start, says: Says::Secret, many: true, quoted: true }),
            State::Tag => {
                let end = line.find('<');
                self.found.push(self.trimmed(0..end.unwrap_or(line.len())));
                if let Some(end) = end {
                    self.pair = (end == start && !self.rest(end).starts_with("</")).then_some((Says::Secret, 1));
                    return Some(end);
                }
            }
            State::Next { says } => {
                let name = Named { text: "", start, says, many: false, quoted: false };
                // The next of a list: `- --password` and `- plum`.
                let item = self.rest(start).strip_prefix("- ").map(|rest| self.skip(line.len() - rest.len()));
                let value = if self.place == Place::Text {
                    // One word, which is no name itself.
                    let text = self.text(whole.clone());
                    let is_name = text.ends_with(':') || text.starts_with('.') || text.contains('_') && text.to_uppercase() == text;
                    (!is_name && !text.contains(char::is_whitespace)).then(|| Value::bare(whole))
                } else if let Some(at) = item.filter(|at| self.quoted(*at).is_none() && !self.rest(*at).starts_with('-')) {
                    Some(Value::bare(self.to_comment(at)))
                } else {
                    self.quoted(item.unwrap_or(start)).map(|q| self.in_quotes(q))
                };
                return Some(value.map_or(0, |v| self.take(v, name, None)));
            }
            State::Pair { left, says } => {
                let ends = self.rest(start).starts_with(['}', ']', '-']) || left == 0;
                self.pair = (!ends).then_some((says, left));
                return Some(0);
            }
            // Lines such as `+------+---+` stand between the rows.
            State::Column { .. } if line.trim().bytes().all(|b| matches!(b, b'-' | b'+' | b'|' | b':' | b'=' | b' ')) => {}
            State::Column { secret, cells, sep } => {
                let row = cells_of(line, sep);
                if row.len() != usize::from(cells) {
                    // Behind the table.
                    return Some(0);
                }
                let name = Named { text: "", start: 0, says: Says::Secret, many: false, quoted: false };
                for cell in row.into_iter().enumerate().filter(|(i, _)| (secret >> i) & 1 == 1).map(|(_, cell)| cell) {
                    self.take(Value::bare(self.unquoted(self.trimmed(cell))), name, None);
                }
            }
        }
        self.next = before;
        None
    }

    /// Below a name without a value: the value, a list of them, or other names.
    fn below(&mut self, start: usize, under: Under) -> Option<usize> {
        let Under { indent, many, names, says, keyed } = under;
        let text = self.rest(start);
        let item = text == "-" || text.starts_with("- ");
        let deeper = start > indent as usize || start == indent as usize && item;
        if !deeper && !text.starts_with(['"', '\'']) {
            return Some(0);
        }
        self.next = State::Below(under);
        if text.starts_with(['#', '{', '}', '[', ']']) {
            return Some(0);
        }
        let whole = Named { text: "", start: indent as usize, says, many, quoted: true };
        let Some((name, value)) = entry(text, true) else {
            let at = if item { self.skip(start + 1) } else { start };
            // The names of secrets, such as `- db_password`.
            let is_name = names::of(self.rest(at), Place::Text).is_some() && is_word(self.rest(at).trim_end()) && text.contains(['_', '-']);
            if names || many && is_name {
                return Some(0);
            }
            self.setting(whole, at, false);
            return None;
        };
        let (at, called) = (start + name.start, text.get(name.clone()).unwrap_or_default());
        let is_key = keyed && is_key(called);
        if !deeper || !(is_value(called) || is_key || many && !names::is_about(called)) {
            self.next = State::Below(Under { names: true, ..under });
            return Some(0);
        }
        let says = if is_key { Says::Secret } else { says };
        self.setting(Named { text: called, start: at, quoted: name.start > 0, says, ..whole }, start + value, false);
        if matches!(self.next, State::Below(_)) {
            self.next = State::Below(Under { names: false, ..under });
        }
        if let State::Block { indent, .. } = self.next {
            self.next = State::Block { indent, under: Some(under) };
        }
        None
    }

    /// Whether a `key` that belongs to `name` is a secret, as of `jwt` and `stripe`.
    fn is_keyed(&self, name: &str) -> bool {
        let is = |name: &str| names::of(&format!("{name}_key"), self.place).is_some_and(|n| n.says == Says::Secret);
        let camel = name.contains(|c: char| c.is_uppercase());
        !name.is_empty() && !names::is_about(name) && (is(name) || camel && is(&name.to_lowercase()))
    }

    /// A list up to `close`. Returns where the rest of the line starts.
    fn list(&mut self, from: usize, close: char, name: Named<'a>) -> Option<usize> {
        let end = self.values(from, Some(close), name);
        if end.is_none() {
            self.next = State::List { close };
        }
        end
    }

    /// Hides the values from `at` on, as in `{"a": "b", "c": ["d", e]}`, where names and marks stay.
    /// Returns where `close` ends, if it comes.
    fn values(&mut self, mut at: usize, close: Option<char>, name: Named<'a>) -> Option<usize> {
        // `{"type": "array"}` says what the values are.
        let (mut set, mut about) = (false, false);
        while let Some(c) = self.rest(at).chars().next() {
            let before = self.text(0..at).chars().next_back().is_none_or(char::is_whitespace);
            match c {
                c if Some(c) == close => return Some(at + 1),
                ':' | '=' => (at, set) = (at + 1, true),
                '{' | '}' | '[' | ']' | '(' | ')' | ',' | ';' => (at, set) = (at + 1, false),
                '#' if before => return None,
                c if c.is_whitespace() => at += c.len_utf8(),
                _ => {
                    let quoted = self.quoted(at);
                    // In a program what has no quotes is no value.
                    let is_one = quoted.is_some() || self.place != Place::Code;
                    let (value, end) = if let Some(quoted) = quoted {
                        let end = quoted.end.unwrap_or(self.line.len());
                        (self.in_quotes(quoted), end)
                    } else {
                        let stops = |c| matches!(c, ',' | '{' | '}' | '[' | ']' | '(' | ')') || !set && matches!(c, ':' | '=');
                        let end = self.rest(at).find(stops).map_or(self.line.len(), |i| at + i);
                        (Value::bare(self.trimmed(at..end)), end)
                    };
                    let is_name = !set && self.rest(end).trim_start().starts_with([':', '=']);
                    let is_about = is_name && names::is_about(self.text(value.range.clone()));
                    if is_one && !is_name && !(set && about) {
                        self.take(value, name, None);
                    }
                    (at, set, about) = (end, false, is_about);
                }
            }
        }
        None
    }

    /// A line of a file made for secrets: every value counts, and names, comments and marks stay.
    fn every_value(&mut self, from: usize) {
        const LOGIN: &[&str] = &["machine", "default", "login", "password", "account", "macdef"];
        const COMMANDS: &[&str] = &[
            "if",
            "then",
            "else",
            "elif",
            "fi",
            "for",
            "do",
            "done",
            "source",
            "source_env",
            "layout",
            "use",
            "dotenv",
            "unset",
            "eval",
            "PATH_add",
        ];
        let mut at = self.skip(from);
        let start = at;
        while let Some(mark) = ["#", ";", "//"].iter().find(|m| self.rest(at).starts_with(**m)) {
            at = self.skip(at + mark.len());
        }
        let (comment, text) = (at > start, self.rest(at).trim_end());
        let is_section = text.starts_with('[') && text.ends_with(']') && !text.contains(['"', '\'', ',']);
        if is_section || !text.contains(char::is_alphanumeric) || comment && from > 0 {
            return;
        }
        let first = self.words(at).next().map_or("", |w| self.text(w));
        let name = Named { text: "", start: at, says: Says::Secret, many: true, quoted: false };
        if text.starts_with('<') {
            self.tags(at);
        } else if from > 0 {
            // Behind the quotes of a value that began on a line before.
            self.found.push(self.to_comment(at));
        } else if text.starts_with(['{', '[', '}', ']']) {
            self.values(at, None, name);
        } else if LOGIN.contains(&first) && self.words(at).nth(1).is_none_or(|w| !matches!(self.text(w), "=" | ":")) {
            let mut named = false;
            for word in self.words(at).collect::<Vec<_>>() {
                named = !named && LOGIN.contains(&self.text(word.clone()));
                if !named {
                    self.found.push(word);
                }
            }
        } else if let Some((range, value)) = entry(text, false) {
            let equals = text.get(range.end..value).is_some_and(|sign| sign.contains('='));
            let called = text.get(range.clone()).unwrap_or_default();
            let single = self.words(at + value).nth(1).is_none();
            if comment && !equals && !single && names::of(called, self.place).is_none() {
                // Prose, such as `# Note: ask for it`.
                return self.by_name(at);
            }
            self.setting(Named { start: at + range.start, quoted: range.start > 0, ..name }, at + value, equals);
            if let State::Quote { comment: in_comment, .. } = &mut self.next {
                *in_comment = comment;
            }
        } else if comment || COMMANDS.contains(&first) {
            for word in self.words(at).collect::<Vec<_>>() {
                if let Some((_, value)) = entry(self.text(word.clone()), true) {
                    self.found.push(word.start + value..word.end);
                }
            }
            self.by_name(at);
        } else {
            self.setting(name, if first == "-" { self.skip(at + 1) } else { at }, false);
        }
    }

    /// The secrets that their names tell.
    fn by_name(&mut self, from: usize) {
        let line = self.line;
        if self.place == Place::Markup {
            self.tags(from);
        }
        // `api:` and `"data": {`, below which keys or all values may be secrets.
        let opens = self.place == Place::Config && line.trim_end().ends_with([':', '{']);
        let hinted = HINT.as_ref().is_some_and(|h| h.is_match(line));
        if self.pair.is_none() && self.place != Place::Env && !opens && !hinted {
            return;
        }
        let Some(finder) = NAME.as_ref() else { return };
        if hinted {
            self.said(from);
            self.calls(from);
            self.kept(from);
        }
        let by_tag = self.pair;
        let mut quotes = Quotes::default();
        // The value that came before its name: `"value": "x", "name": "DB_PASSWORD"`.
        let mut early: Option<Value> = None;
        let mut at = from;
        while let Some(found) = finder.find_at(line, at) {
            at = found.end();
            let (range, text) = (found.range(), found.as_str());
            let inside = quotes.at(line, range.start);
            // `API key: …` and `"Secret Key": …` are one name in two words, and so is the key of
            // `"jwt": { "key": … }`.
            let two = if is_key(text) { self.in_two(&range, inside.is_some()) } else { None };
            let keyed = self.keyed && is_key(text);
            if let Some(name) = self.names_one(&range).filter(|_| two.is_none() && !keyed) {
                let objects = early.as_ref().is_some_and(|v| self.text(v.range.end..range.start).contains(['}', '>']));
                match (name, early.take().filter(|_| !objects)) {
                    (Some(says), Some(value)) => _ = self.take(value, Named { text: "", start: 0, says, many: false, quoted: true }, None),
                    (name, _) => self.pair = name.map(|says| (says, PAIR)),
                }
                continue;
            }
            // What follows `"password"` stands in no quotes.
            let inside = inside.filter(|quote| !self.rest(range.end).starts_with(*quote));
            let quoted = self.text(0..range.start).ends_with(['"', '\'', '`']) && self.rest(range.end).starts_with(['"', '\'', '`']);
            let start = range.start - usize::from(quoted);
            if is_value(text) {
                if let Some((says, _)) = self.pair.take() {
                    at = self.value_of(Named { text, start, says, many: false, quoted }, range.end, None).max(at);
                    continue;
                }
                early = self.after_sign(range.end).and_then(|at| self.quoted(at)).map(|q| self.in_quotes(q));
            }
            // `?key=` of an address is the key to a service, but a `key` in the text of a program is mostly
            // something else.
            let set = self.rest(range.end).starts_with('=');
            let asked = set && text == "key" && self.text(0..range.start).ends_with(['?', '&']);
            let other = inside.is_some() && self.place == Place::Code && text == "key";
            let what = match names::of(text, self.place) {
                _ if asked => Some(Name { says: Says::Perhaps, many: false }),
                _ if other => None,
                // In the middle of a text, such as an address, names are as in settings.
                None if inside.is_some() && set => names::of(text, Place::Text),
                what => what,
            };
            let secret = Some(Name { says: Says::Secret, many: false });
            let (what, start) = match two {
                Some(from) if what.is_none_or(|n| n.says == Says::Perhaps) => (secret, from),
                _ if keyed => (secret, start),
                _ => (what, start),
            };
            if what.is_none() {
                self.keyed_parent(text, start, range.end);
            }
            // `"unexpected token": …` says something about one.
            let is_sentence = |says| says == Says::Perhaps && !quoted && self.rest(range.end).starts_with(['"', '\'']);
            if let Some(Name { says, many }) = what.filter(|name| !is_sentence(name.says)) {
                at = self.value_of(Named { text, start, says, many, quoted }, range.end, inside).max(at);
            }
        }
        if self.place == Place::Markup && line.trim_end().ends_with('>') {
            // What an attribute said is for its own tag.
            self.pair = by_tag;
        }
        if let (State::Plain, Some((says, left))) = (self.next, self.pair) {
            self.next = State::Pair { left: left.saturating_sub(1), says };
        }
        if self.place == Place::Env
            && let Some((_, value)) = line.split_once('=')
        {
            // Under any name: what has no order in it, and a name with its password.
            let name = Named { text: "", start: 0, says: Says::Secret, many: false, quoted: false };
            let value = self.unquoted(self.trimmed(line.len() - value.len()..self.to_comment(0).end.max(line.len() - value.len())));
            let text = self.text(value.clone());
            if RANDOM.as_ref().is_some_and(|r| r.is_match(text)) && is_random(text) {
                self.take(Value::bare(value), name, None);
            } else if let Some((user, password)) = text.split_once(':')
                && is_word(user)
                && !password.contains([':', '/', ' '])
                && !is_number(password)
            {
                self.take(Value::bare(value.start + user.len() + 1..value.end), name, None);
            }
        }
    }

    /// Where a name in two words starts, such as `API key` in a text or `"Secret Key"`, whose second word
    /// is at `range`.
    fn in_two(&self, range: &Range<usize>, quoted: bool) -> Option<usize> {
        let before = self.text(0..range.start).strip_suffix(' ')?;
        let first = before.rsplit(|c: char| !c.is_alphanumeric()).next().filter(|w| !w.is_empty())?;
        let called = format!("{first}_{}", self.text(range.clone()));
        let fits = quoted || self.place == Place::Text;
        (fits && names::of(&called, self.place).is_some_and(|n| n.says == Says::Secret)).then(|| before.len() - first.len())
    }

    /// Whether `name` such as `api` or `stripe` has no value of its own, so that a `key` below it or in its
    /// braces is a secret.
    fn keyed_parent(&mut self, name: &str, start: usize, end: usize) {
        let rest = self.rest(end).trim_start_matches(['"', '\'']).trim_start();
        let Some(text) = rest.strip_prefix([':', '=']).map(str::trim) else { return };
        let below = (text.is_empty() || text == "{" || text.starts_with('#')) && self.place != Place::Code;
        if !(below || text.starts_with('{')) || !self.is_keyed(name) {
            return;
        }
        if below {
            self.next = State::Below(Under { indent: start as u32, many: false, names: false, says: Says::Secret, keyed: true });
        } else {
            self.keyed = true;
        }
    }

    /// What is named by `name: DB_PASSWORD` or `variable "db_password"`. `Some(None)`: something that is
    /// no secret.
    fn names_one(&self, name: &Range<usize>) -> Option<Option<Says>> {
        let text = self.text(name.clone());
        if !is_pair_name(text) {
            return None;
        }
        let at = if text == "variable" { self.skip(name.end) } else { self.after_sign(name.end)? };
        let range = match self.quoted(at) {
            Some(quoted) => quoted.range,
            None if self.place == Place::Code => return None,
            None => at..at + self.rest(at).find(|c: char| c.is_whitespace() || matches!(c, ',' | '}' | '&')).unwrap_or(self.rest(at).len()),
        };
        let called = self.text(range);
        if is_random(called) {
            // `key = "Xk7…"` holds a key, and names nothing.
            return None;
        }
        Some(names::of(called, Place::Config).filter(|_| is_word(called)).map(|n| n.says))
    }

    /// Where the value starts when `:` or `=` is at `at`.
    fn after_sign(&self, at: usize) -> Option<usize> {
        let sign = SIGN.as_ref()?.captures(self.rest(at))?;
        matches!(sign.get(1)?.as_str(), ":" | "=").then_some(at + sign.get(0)?.end())
    }

    /// Hides the value of `name`, which ends at `end`. `inside`: the quotes it stands in. Returns where
    /// to go on.
    fn value_of(&mut self, name: Named<'a>, end: usize, inside: Option<char>) -> usize {
        let Some(sign) = SIGN.as_ref().and_then(|s| s.captures(self.rest(end))) else { return self.without_sign(name, end, inside) };
        let at = end + sign.get(0).map_or(0, |m| m.end());
        let (sign, rest) = (sign.get(1).map_or("", |m| m.as_str()), self.rest(at));
        let before = self.text(0..name.start);
        // `$(pwd)`, an address with a token in place of a name, and the outcome of a test.
        if before.ends_with("$(") || before.ends_with("//") || name.text == "PASS" && sign == ":" && self.place != Place::Config {
            return end;
        }
        if before.ends_with("${") {
            // `${PASSWORD:-plum}`, and `${db.password:plum}` outside scripts.
            let colon = sign == ":" && self.place != Place::Shell && !rest.starts_with(['?', '+']);
            let Some(text) = rest.strip_prefix('-').or((sign == ":=" || colon).then_some(rest)) else { return end };
            let start = self.line.len() - text.len();
            let len = text.find('}').unwrap_or(text.len());
            return self.take(Value::bare(start..start + len), name, inside);
        }
        // `secrets::read`, and the end of a text that is put together: `"token=" + token`.
        if sign == ":" && rest.starts_with(':') || inside.is_some_and(|q| rest.starts_with(q)) && !rest.starts_with("\"\"\"") {
            return end;
        }
        let is_header = ["authorization", "proxy-authorization", "cookie", "set-cookie"].iter().any(|h| name.text.eq_ignore_ascii_case(h));
        let name = if is_header { Named { says: Says::Secret, ..name } } else { name };
        let quoted = self.quoted(at);
        let value = match (quoted, sign) {
            (_, "(" | "||" | "??" | "or") if self.place != Place::Code || name.says == Says::Perhaps => return end,
            // `"a_password" or "b"` are two names.
            (_, "||" | "??" | "or") if name.quoted && !self.text(end..at).contains(')') => return end,
            // `check_password("me", "plum")`
            (_, "(") => return self.values(at, Some(')'), name).unwrap_or(self.line.len()),
            (None, "," | "||" | "??" | "or") => return end,
            // `["--password", "plum"]`
            (Some(q), ",") if name.quoted && name.text.starts_with('-') => self.in_quotes(q),
            // `get("API_KEY", "x")` and `put("a", "API_KEY", "x")`, but not `["password", "token"]`.
            (Some(q), ",") if !self.is_argument(before, name.quoted) || names::of(self.text(q.range.clone()), Place::Text).is_some() => return end,
            // The arm of a match, where the name is no text, but not an entry of Perl or Puppet that stands
            // first or after another.
            (_, "=>") if self.place == Place::Code && !name.quoted && !before.ends_with(':') && !is_entry(before) => return end,
            (Some(q), _) if self.place != Place::Shell || sign == "," || inside.is_some() => {
                let (close, value) = (q.end, self.in_quotes(q));
                let range = value.range.clone();
                let scheme = is_header && is_scheme(self.text(range.clone()).trim());
                let at = self.take(value, name, inside);
                let taken = at == range.end && range.start < range.end;
                return match close {
                    Some(close) if self.place == Place::Code && (taken || scheme) => self.more(close, name, scheme),
                    _ => at,
                };
            }
            (_, ":") if inside.is_some() && self.place == Place::Code && !is_header && !name.text.contains('-') => return end,
            _ if let Some(quote) = inside => self.in_text(at, quote, before.ends_with(['?', '&']), is_header),
            _ => match self.place {
                // `--set password=plum --set a=b` in a command that a setting holds.
                Place::Config if sign == "=" && before.contains(": ") && !self.rest(end).starts_with([' ', '\t']) => self.word(at),
                Place::Env | Place::Config | Place::Packages => return self.setting(name, at, sign != ":"),
                Place::Shell if sign == "=" && self.rest(end).starts_with("= ") => return end,
                Place::Shell if let Some(cmdlet) = CMDLET.as_ref().and_then(|c| c.find(rest)) => {
                    // `ConvertTo-SecureString "plum" -AsPlainText`
                    let quoted = self.words(at + cmdlet.end()).find_map(|w| self.quoted(w.start));
                    match quoted.filter(|_| cmdlet.as_str() == "ConvertTo-SecureString") {
                        Some(quoted) => self.in_quotes(quoted),
                        None => return end,
                    }
                }
                Place::Shell => self.word(at),
                Place::Text => return self.prose(name, at, sign, is_header),
                Place::Code => return self.code(name, at, sign),
                // `<value>Server=db;Password=plum</value>`
                _ if sign == "=" && name.says == Says::Secret && before.contains('>') && !before.contains("<script") => {
                    return self.prose(name, at, sign, false);
                }
                _ => return end,
            },
        };
        self.take(value, name, inside)
    }

    /// Whether a name after `before` is an argument of a call that its value follows: the first one, or a
    /// later one in quotes, as in `buildConfigField("String", "API_KEY", "plum")` and the same without
    /// brackets in Gradle.
    fn is_argument(&self, before: &str, quoted: bool) -> bool {
        let before = before.trim_end();
        let open = open_bracket(before);
        let command = open.is_none() && before.split_whitespace().next().is_some_and(is_word) && before.contains(' ');
        matches!(self.place, Place::Code | Place::Shell) && (before.ends_with('(') || quoted && (open == Some('(') || command))
    }

    /// The rest of a value in quotes that is put together, as in `"abc" + "def"`, also on the next line.
    /// `call`: what is added may be in a call, as in `'Basic ' + btoa('me:plum')`. Returns where to go on.
    fn more(&mut self, mut end: usize, name: Named<'a>, call: bool) -> usize {
        loop {
            let rest = self.rest(end).trim_start();
            let Some(next) = rest.strip_prefix('+').or(rest.strip_prefix('\\').filter(|r| r.trim().is_empty())) else { return end };
            let mut at = self.skip(self.line.len() - next.len());
            if at == self.line.len() {
                self.next = State::Next { says: name.says };
                return at;
            }
            let head = self.rest(at).find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')));
            if let Some(len) = head.filter(|len| call && *len > 0 && self.rest(at + len).starts_with('(')) {
                at = self.skip(at + len + 1);
            }
            let Some(quoted) = self.quoted(at) else { return end };
            let Some(close) = quoted.end else { return self.line.len() };
            let mut value = self.in_quotes(quoted);
            // The name and password of `btoa('me:plum')`.
            if let Some((user, _)) = self.text(value.range.clone()).split_once(':').filter(|_| call) {
                value.range.start += user.len() + 1;
            }
            self.take(value, name, None);
            end = close;
        }
    }

    /// `--password value`, `ENV API_KEY value`, `password value` of a file for logins, and the next cell of
    /// a table.
    fn without_sign(&mut self, name: Named<'a>, end: usize, inside: Option<char>) -> usize {
        let words: Vec<Range<usize>> = self.words(0).collect();
        let first = words.first().map_or("", |w| self.text(w.clone()));
        let at = self.skip(end);
        let next = self.rest(at);
        if self.place == Place::Text && first.starts_with('|') {
            // The name ends its cell, and `| Hide secrets |` says what something does.
            let marks = |c: char| c.is_whitespace() || matches!(c, '`' | '*');
            let alone = !name.many || self.text(0..name.start).trim_end_matches(marks).ends_with('|');
            let Some(cell) = next.trim_start_matches(marks).strip_prefix('|').filter(|_| alone) else { return end };
            let start = self.line.len() - cell.len();
            let range = self.trimmed(start..start + cell.find('|').unwrap_or(cell.len()));
            let text = self.text(range.clone());
            let value = self.unquoted(range);
            if text.contains(char::is_whitespace) || is_type(text) || names::of(text, Place::Text).is_some() {
                return end;
            }
            return self.take(Value::bare(value), name, None);
        }
        if self.place == Place::Text
            && name.says == Says::Secret
            && let Some(at) = self.label_end(name, end)
        {
            return self.prose(name, at, ":", false);
        }
        // `The password is "plum".`, but not `The password is "DB_PASSWORD".`
        let is_value = |q: &Quoted| q.end.is_some() && names::of(self.text(q.range.clone()), Place::Text).is_none();
        if self.place == Place::Text
            && name.says == Says::Secret
            && let Some(quoted) = self.said_to_be(end).and_then(|at| self.quoted(at)).filter(is_value)
        {
            let value = self.in_quotes(quoted);
            return self.take(value, name, None);
        }
        // The word the name is in, and the one before it.
        let own = words.iter().position(|w| w.contains(&name.start)).unwrap_or(words.len());
        let before = own.checked_sub(1).and_then(|i| words.get(i)).map_or("", |w| self.text(w.clone()));
        if self.place == Place::Code {
            // `#define API_KEY "plum"`, and `storePassword "plum"` of Gradle.
            let is_set = first == "#define" && own == 1 || own == 0 && words.first().is_some_and(|w| w.start == name.start);
            let ends = |close: usize| self.rest(close).trim_start().trim_start_matches([';', ')']).is_empty();
            let Some(quoted) = self.quoted(at).filter(|q| is_set && q.end.is_some_and(ends)) else { return end };
            let value = self.in_quotes(quoted);
            return self.take(value, name, None);
        }
        // `aws configure set NAME value`, and `set -x NAME value` of fish.
        let is_set = SETTERS.iter().any(|s| before.eq_ignore_ascii_case(s))
            || before == "set" && (self.place != Place::Text || own == 1)
            || first == "set" && before.starts_with('-');
        // `bindpw plum` and `mail.password plum` of settings that need no sign, at the start of a line.
        let alone = words.len() == 2 && name.start == 0 && words.first().is_some_and(|w| w.end == end);
        let says = name.text.starts_with("--")
            || is_set && !is_prose(next)
            || self.place == Place::Shell && (name.text.starts_with('-') || matches!(first, "ENV" | "ARG"))
            || self.place == Place::Env && matches!(first, "machine" | "default" | "login" | "password")
            || self.place == Place::Config && name.says == Says::Secret && alone;
        if says && next.is_empty() && self.place == Place::Config && first == "-" {
            // `- --password` in a list, with the value as the next.
            self.next = State::Next { says: name.says };
        }
        if !says || at == end || next.starts_with('-') || next.is_empty() {
            return end;
        }
        let value = match inside {
            Some(quote) => Value::bare(at..at + next.find(|c: char| c == quote || c.is_whitespace()).unwrap_or(next.len())),
            None => self.word(at),
        };
        self.take(value, name, inside)
    }

    /// Where a value in quotes may start in `the password is "plum"`, whose name ends at `end`.
    fn said_to_be(&self, end: usize) -> Option<usize> {
        let rest = self.rest(end).strip_prefix(' ')?;
        let value = ["is ", "was "].iter().find_map(|word| rest.strip_prefix(word))?;
        Some(self.line.len() - value.len())
    }

    /// Where the value starts in `Password for the elastic user: plum` of a text, whose name ends at `end`.
    fn label_end(&self, name: Named<'a>, end: usize) -> Option<usize> {
        let is_label = self.words(0).take_while(|w| w.end <= name.start).count() <= 3;
        let rest = self.rest(end);
        let between = rest.get(..rest.find(": ")?)?;
        let words: Vec<&str> = between.split_whitespace().collect();
        let says = words.first().is_some_and(|w| ["for", "is", "was"].contains(w)) && !words.iter().any(|w| is_type(w));
        let at = self.skip(end + between.len() + 1);
        (is_label && says && words.len() <= 8 && !between.contains(['=', ',']) && at < self.line.len()).then_some(at)
    }

    /// The value of a setting: to the end of the line, in quotes, or on the lines below.
    fn setting(&mut self, name: Named<'a>, at: usize, equals: bool) -> usize {
        let range = self.to_comment(at);
        let (text, indent) = (self.text(range.clone()), name.start as u32);
        if self.place == Place::Packages && (text.is_empty() || text.starts_with(['[', '{'])) {
            // Features and packages, such as `auth = ["server"]`.
            return at;
        }
        if text.is_empty() || text == "{" {
            if !equals || text == "{" {
                let says = if name.says == Says::Coded { Says::Coded } else { Says::Secret };
                let (many, keyed) = (name.many && name.says != Says::Perhaps, self.is_keyed(name.text));
                self.next = State::Below(Under { indent, many, names: false, says, keyed });
            }
            return range.end;
        }
        // `password = <<-EOT`, which ends at `EOT`.
        if text.strip_prefix("<<").is_some_and(|word| is_end_word(word.trim_start_matches(['-', '~']).trim_matches(['"', '\'']))) {
            self.next = State::Here;
            return range.end;
        }
        if let Some(marks) = text.strip_prefix(['|', '>'])
            && marks.chars().all(|c| matches!(c, '+' | '-' | '1'..='9'))
        {
            self.next = State::Block { indent, under: None };
            return range.end;
        }
        let ends = |close: char| text.trim_end_matches(',').ends_with(close);
        if text.starts_with('[') && (!equals || text == "[" || ends(']')) {
            return self.list(at + 1, ']', name).unwrap_or(self.line.len());
        }
        if text.starts_with('{') && !text.starts_with("{{") && (!equals || ends('}')) && text.contains([':', '=']) {
            if name.many {
                return self.values(at + 1, Some('}'), name).unwrap_or(self.line.len());
            }
            // Names of their own, such as `{"type": "string", "value": "plum"}`, where the value is the secret.
            self.keyed = self.is_keyed(name.text);
            self.pair = Some((name.says, 1));
            return at + 1;
        }
        if let Some(quoted) = self.quoted(at) {
            // `ab'c d'` and `"ab"cd` are one value.
            let more = quoted.end.map_or("", |end| self.text(end..range.end)).trim_start();
            if more.is_empty() || more.starts_with([',', ';', '}', ']', ')', '/']) {
                let end = quoted.end.unwrap_or(range.end);
                let value = self.in_quotes(quoted);
                self.take(value, name, None);
                return end;
            }
        }
        // Between brackets a value ends at a comma.
        let before = self.text(0..name.start);
        let in_list = ['{', '['].iter().any(|open| before.contains(*open));
        let len = text.find([',', '}', ']']).filter(|_| in_list).unwrap_or(text.len());
        let len = if name.quoted { text.get(..len).unwrap_or_default().trim_end_matches(',').len() } else { len };
        self.take(Value::bare(self.trimmed(at..at + len)), name, None)
    }

    /// A word of a command: it goes on behind quotes, and over a space with a backslash before it.
    fn word(&self, at: usize) -> Value {
        let (mut open, mut skip, mut deep) = (None, false, 0);
        let mut end = self.line.len();
        for (i, c) in self.rest(at).char_indices() {
            match (c, open) {
                _ if skip => skip = false,
                ('\\', None | Some('"')) => skip = true,
                (c, Some(quote)) => open = Some(quote).filter(|q| *q != c),
                ('"' | '\'' | '`', None) => open = Some(c),
                ('(', None) => deep += 1,
                (')', None) if deep > 0 => deep -= 1,
                (c, None) if deep == 0 && (c.is_whitespace() || matches!(c, ';' | '|' | '&' | ')')) => {
                    end = at + i;
                    break;
                }
                _ => {}
            }
        }
        match self.quoted(at).filter(|q| q.end.is_none_or(|e| e == end)) {
            Some(quoted) => self.in_quotes(quoted),
            None => {
                let goes_on = open.filter(|_| matches!(self.place, Place::Shell | Place::Env));
                Value { then: goes_on.map_or(State::Plain, |mark| State::Quote { mark, wide: false, comment: false }), ..Value::bare(at..end) }
            }
        }
    }

    /// The value of a name within a text in quotes, such as `Password=…;` or `?token=…&`.
    fn in_text(&self, at: usize, quote: char, in_address: bool, is_header: bool) -> Value {
        let rest = self.rest(at);
        let end = close_of(self.line, at, quote, false).map_or(rest.len(), |c| c.start - at);
        // A line of its own begins at `\n`.
        let text = rest.get(..end).unwrap_or_default();
        let text = ["\\n", "\\r"].iter().filter_map(|line| text.find(line)).min().and_then(|end| text.get(..end)).unwrap_or(text);
        let end = text.find(|c: char| c == ';' && !is_header || in_address && (c == '&' || c.is_whitespace())).unwrap_or(text.len());
        let another = ANOTHER.as_ref().and_then(|a| a.find(text)).filter(|_| !is_header).map_or(end, |m| m.start());
        Value::bare(at..at + end.min(another))
    }

    /// The value of a name in output, notes and other text.
    fn prose(&mut self, name: Named<'a>, at: usize, sign: &str, is_header: bool) -> usize {
        let range = self.trimmed(at..self.line.len());
        let text = self.text(range.clone());
        let label = self.words(0).take_while(|w| w.end <= name.start).count() <= 3;
        if text.is_empty() {
            if sign == ":" && label {
                self.next = State::Next { says: name.says };
            }
            return at;
        }
        // How many tests there were.
        let is_test = name.text.eq_ignore_ascii_case("pass") && text.contains("fail");
        // `[password]: https://example.com` of a note is only a name for an address.
        let is_link = sign == ":" && self.line.trim_start().starts_with('[') && text.starts_with("http");
        let ends = |c: char| c.is_whitespace() || name.quoted && matches!(c, ',' | '}' | ']');
        let word = text.find(ends).unwrap_or(text.len());
        let in_address = self.text(0..name.start).ends_with(['?', '&']);
        let stops = |c| c == ';' || self.place == Place::Markup && c == '<' || in_address && matches!(c, '&' | ')' | ']' | '>' | '"' | '\'' | '`');
        let word = if sign == ":" { word } else { text.find(stops).unwrap_or(word).min(word) };
        if is_test || is_link || is_nothing(text) || sign == ":" && !is_header && is_prose(text) || is_type(text.get(..word).unwrap_or_default()) {
            return at;
        }
        let cookie = name.text.to_ascii_lowercase();
        if is_header && cookie.ends_with("cookie") {
            // Of `session=plum; Path=/` only what follows the names, and of all of them in a request.
            let mut start = range.start;
            for part in text.split(';').take(if cookie == "cookie" { usize::MAX } else { 1 }) {
                let value = part.find('=').map_or(part.len(), |i| i + 1);
                self.found.push(start + value..start + part.len());
                start += part.len() + 1;
            }
            return range.end;
        }
        let len = match (sign, name.says) {
            _ if is_header => text.len(),
            (":", Says::Secret) if label => ANOTHER.as_ref().and_then(|a| a.find(text)).map_or(text.len(), |m| m.start()),
            _ => word,
        };
        let value = text.get(..len).unwrap_or_default().trim_end_matches(',');
        // `(password=plum)`
        let before = self.text(0..name.start);
        let close = [('(', ')'), ('[', ']'), ('{', '}')].iter().find(|(open, close)| before.contains(*open) && value.ends_with(*close));
        let len = value.len() - usize::from(close.is_some());
        self.take(Value::bare(range.start..range.start + len), name, None)
    }

    /// The value of a name in a program: only what is in quotes is one.
    fn code(&mut self, name: Named<'a>, at: usize, sign: &str) -> usize {
        let rest = self.rest(at);
        if rest.trim_end().is_empty() {
            self.next = State::Next { says: name.says };
            return at;
        }
        let made = MADE.as_ref().and_then(|m| m.find(rest)).map(|m| at + m.end());
        // `process.env.PASSWORD || "x"` and `getenv("X", "x")`.
        let or = FALLBACK.as_ref().and_then(|f| f.find(rest)).map(|m| at + m.end() - 1);
        let typed = TYPE.as_ref().and_then(|t| t.find(rest)).filter(|_| sign == ":").map(|m| at + m.end());
        if let Some(quoted) = [made, or, typed].into_iter().flatten().find_map(|at| self.quoted(at)) {
            let value = self.in_quotes(quoted);
            return self.take(value, name, None);
        }
        let close = if rest.starts_with('(') { ')' } else { ']' };
        if rest.starts_with('(') || rest.starts_with('[') && name.many && name.says == Says::Secret {
            return self.list(at + 1, close, name).unwrap_or(self.line.len());
        }
        at
    }

    /// `<password>x</password>`, `<string name="api_key">x</string>`, and the name in
    /// `<name>DB_PASSWORD</name>`.
    fn tags(&mut self, from: usize) {
        for tag in TAG.iter().flat_map(|t| t.captures_iter(self.line)).filter(|t| t.get(0).is_some_and(|t| t.start() >= from)) {
            let part = |i| tag.get(i).map(|m: regex::Match<'_>| m.range()).unwrap_or_default();
            let (all, name, attributes) = (part(0), part(1), part(2));
            if self.every {
                let mut at = attributes.start;
                while let Some(quoted) = self.text(at..attributes.end).find(['"', '\'']).and_then(|i| self.quoted(at + i)) {
                    at = quoted.end.unwrap_or(attributes.end);
                    self.found.push(quoted.range);
                }
            }
            // `<password><![CDATA[plum]]></password>`
            let data = self.rest(all.end).strip_prefix("<![CDATA[").map(|rest| all.end + 9..all.end + 9 + rest.find("]]>").unwrap_or(rest.len()));
            let from = data.as_ref().map_or(all.end, |data| data.end);
            let end = self.rest(from).find('<').map(|i| from + i);
            let text = data.unwrap_or_else(|| self.trimmed(all.end..end.unwrap_or(self.line.len())));
            let tag = self.text(name.clone());
            let by = ATTRIBUTE.as_ref().and_then(|a| a.captures(self.text(attributes))?.get(1)).map_or("", |m| m.as_str());
            if is_pair_name(tag) {
                self.pair = names::of(self.text(text.clone()), Place::Config).map(|n| (n.says, PAIR));
                continue;
            }
            let told = [tag, by].into_iter().find_map(|called| Some((called, names::of(called, Place::Config)?.says)));
            let before = || self.pair.filter(|_| is_value(tag) || tag == "string").map(|(says, _)| (tag, says));
            let Some((called, says)) = told.or_else(before).or(self.every.then_some((tag, Says::Secret))) else { continue };
            self.pair = None;
            let is_empty = text.is_empty();
            self.take(Value::bare(text), Named { text: called, start: name.start, says, many: false, quoted: false }, None);
            if is_empty && !self.text(all).ends_with("/>") && !end.is_some_and(|end| self.rest(end).starts_with("</")) {
                // `<property name="password"><value>`, also on two lines.
                (self.pair, self.next) = (Some((says, 1)), if end.is_none() { State::Tag } else { State::Plain });
            }
        }
    }

    /// The text in quotes that starts at `at`.
    fn quoted(&self, at: usize) -> Option<Quoted> {
        // Such as b"…" and r#"…", which only programs have.
        let is_sign = |b: &u8| b.is_ascii_alphabetic() || matches!(b, b'@' | b'$' | b'#');
        let sign = if self.place == Place::Code { self.rest(at).bytes().take(3).take_while(is_sign).count() } else { 0 };
        let rest = self.rest(at + sign);
        // `{\"password\":\"plum\"}` in a log.
        let escaped = usize::from(rest.starts_with('\\'));
        let mark = rest.get(escaped..)?.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
        let wide = rest.get(..3).is_some_and(|r| r.chars().all(|c| c == mark));
        let start = at + sign + escaped + if wide { 3 } else { 1 };
        let close = if escaped > 0 {
            self.rest(start).find(&format!("\\{mark}")).map(|i| start + i..start + i + 2)
        } else {
            close_of(self.line, start, mark, wide)
        };
        let end = close.as_ref().map_or(self.trimmed(start..self.line.len()).end.max(start), |c| c.start);
        Some(Quoted { range: start..end, mark, wide, end: close.map(|c| c.end) })
    }

    /// The value in quotes, which may go on in the next line.
    fn in_quotes(&self, quoted: Quoted) -> Value {
        let Quoted { mut range, mark, wide, end } = quoted;
        // `"\"plum\""`, a text in quotes within a program.
        let text = self.text(range.clone());
        if text.len() >= 4 && text.starts_with("\\\"") && text.ends_with("\\\"") {
            range = range.start + 2..range.end - 2;
        }
        let goes_on = match self.place {
            Place::Text | Place::Markup | Place::Key | Place::Nameless => false,
            Place::Code => wide || mark == '`' || self.line.ends_with('\\'),
            _ => true,
        };
        let then = if end.is_none() && goes_on { State::Quote { mark, wide, comment: false } } else { State::Plain };
        Value { range, quote: Some(mark), then }
    }

    /// Without the quotes or signs around it.
    fn unquoted(&self, range: Range<usize>) -> Range<usize> {
        let signs = ['"', '\'', '`', '*'];
        let text = self.text(range.clone());
        let start = range.end - text.trim_start_matches(signs).len();
        start..start + text.trim_matches(signs).len()
    }

    /// Hides `value` if it is a secret. Returns where to go on: behind it, or at its start.
    fn take(&mut self, value: Value, name: Named<'a>, inside: Option<char>) -> usize {
        let range = self.trimmed(value.range.clone());
        if self.text(range.clone()).is_empty() {
            self.next = value.then;
            return value.range.end;
        }
        let Some(range) = self.secret_part(&value, range, name, inside) else { return value.range.start };
        if value.then != State::Plain {
            self.next = value.then;
        }
        self.found.push(range);
        value.range.end
    }

    /// What of a value is the secret: nothing if it only says where that is, or if it is something else.
    fn secret_part(&self, value: &Value, range: Range<usize>, name: Named<'a>, inside: Option<char>) -> Option<Range<usize>> {
        if self.every {
            return Some(range);
        }
        let text = self.text(range.clone());
        // `Basic bWU6…` after Authorization, where the credential may come later or be filled in.
        if name.text.to_ascii_lowercase().contains("auth") {
            if is_scheme(text) {
                return None;
            }
            if let Some((scheme, rest)) = text.split_once(' ')
                && is_scheme(scheme)
            {
                let rest = rest.trim_start();
                let is_filled = REFERENCE.as_ref().is_some_and(|r| r.is_match(rest));
                return (!is_filled).then(|| self.secret_part(value, range.end - rest.len()..range.end, name, inside.or(value.quote))).flatten();
            }
        }
        if let Some(name) = text.strip_prefix("${").and_then(|t| t.strip_suffix('}')).filter(|n| n.starts_with('{') || !n.contains('}')) {
            // `${PASSWORD:-plum}`
            return name.find(":-").map(|i| range.start + i + 4..range.end - 1);
        }
        let is_one = !self.is_reference(text, value, name, inside) && !is_nothing(text) && !self.is_text(text, value, name, inside);
        let looks = match name.says {
            Says::Secret => self.is_possible(text, name),
            // A `key` is so many other things that only one without any order counts.
            Says::Perhaps if value.quote.is_none() && name.text.eq_ignore_ascii_case("key") => is_random(text),
            Says::Perhaps => self.is_likely(text, name),
            Says::Coded => is_coded(text),
        };
        (is_one && looks).then_some(range)
    }

    /// Whether `text` only says where the value is.
    fn is_reference(&self, text: &str, value: &Value, name: Named<'a>, inside: Option<char>) -> bool {
        let within = |open: &str, close: &str| text.strip_prefix(open).and_then(|t| t.strip_suffix(close));
        let (code, shell) = (self.place == Place::Code, self.place == Place::Shell || name.text.starts_with('-'));
        within("$(", ")").is_some()
            || within("{{", "}}").is_some()
            || text.contains("${{")
            || within("%", "%").is_some_and(is_word)
            || within("<", ">").is_some_and(|n| {
                let is_note = n.bytes().all(|b| b.is_ascii_lowercase() || matches!(b, b'-' | b'_'));
                is_note || n.to_lowercase().starts_with("your") || names::of(n, Place::Text).is_some()
            })
            || code && within("#{", "}").is_some()
            || code && inside.is_some() && (within("{", "}").is_some() || FILLED.as_ref().is_some_and(|f| f.is_match(text)))
            || shell && value.quote != Some('\'') && text.strip_prefix('$').is_some_and(is_word)
            || shell && value.quote == Some('`')
            // `$http_authorization` of a server's settings, and `#/definitions/secret` of a schema.
            || value.quote.is_none() && text.strip_prefix('$').is_some_and(|n| n.contains('_') && n.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
            || text.starts_with("#/")
            || is_rules(text)
            || value.quote.is_none() && ELSEWHERE.as_ref().is_some_and(|e| e.is_match(text))
    }

    /// Whether `text` is there to be read: a sentence, or what stands beside a field.
    fn is_text(&self, text: &str, value: &Value, name: Named<'a>, inside: Option<char>) -> bool {
        let in_program = matches!(self.place, Place::Code | Place::Markup);
        let is_comment = self.line.trim_start().starts_with(['#', '/']);
        if (value.quote.is_some() || inside.is_some() || in_program || is_comment) && is_prose(text)
            || in_program && value.quote.is_some() && is_type(text)
        {
            return true;
        }
        if text.contains(|c: char| c.is_ascii_digit()) {
            return false;
        }
        // What it is called, and "New password" and "Password" beside a field in any place.
        let (of, own) = (names::words(name.text), names::words(text));
        let same = |w: &String| of.contains(w);
        let spaced = text.contains(char::is_whitespace) && own.iter().any(same);
        let capital = text.chars().next().is_some_and(char::is_uppercase) && is_word(text);
        let is_name = in_program || self.place == Place::Text && text.contains('_');
        is_name && (own.iter().all(same) || spaced)
            || value.quote.is_some() && self.place != Place::Env && (spaced || capital && own.iter().all(same))
    }

    /// Whether the value of a name that means a secret can be one.
    fn is_possible(&self, text: &str, name: Named<'a>) -> bool {
        // The folder a program runs in, and `--password PASSWORD` where a text says how to call something.
        let is_folder = name.text.to_ascii_lowercase().ends_with("pwd") && (text.starts_with(['/', '~']) || text.get(1..3) == Some(":\\"));
        let is_call = name.text.starts_with('-') && text.chars().all(|c| c.is_ascii_uppercase() || c == '_');
        // One of several things that are numbered.
        let is_count = matches!(self.place, Place::Code | Place::Markup | Place::Text)
            && (text.len() < 3 && is_number(text) || text.len() < 5 && text.starts_with("0x"));
        let is_version = self.place == Place::Packages && VERSION.as_ref().is_some_and(|v| v.is_match(text));
        let is_address = text.starts_with("http") && text.contains("://") && !name.text.to_ascii_lowercase().contains("hook");
        !is_address && !is_folder && !is_call && !is_count && !is_version && !(name.many && is_number(text) && text.len() < 6)
    }

    /// Whether the value of a name that is an everyday word too looks like a secret.
    fn is_likely(&self, text: &str, name: Named<'a>) -> bool {
        if is_number(text) {
            return !name.many && text.len() >= 4 && !name.text.to_ascii_lowercase().ends_with("seed");
        }
        let is_version = VERSION.as_ref().is_some_and(|v| v.is_match(text)) && !text.contains(':');
        if is_version || text.contains("://") || text.chars().filter(|c| c.is_alphanumeric()).count() < 3 || !self.is_possible(text, name) {
            return false;
        }
        // Words with a number at the end, as `rust-analyzer/flycheck/0`, are a name.
        let is_long = text.len() >= 16 && !is_plain(text.trim_end_matches(|c: char| c.is_ascii_digit()));
        match self.place {
            Place::Code | Place::Packages => is_long && !text.contains(char::is_whitespace),
            // No word, and no piece of a program.
            Place::Text if !name.text.starts_with('-') => {
                !text.contains(['(', ')', '[', ']', '{', '}', '<', '>']) && (is_long || text.contains(|c: char| c.is_ascii_digit()))
            }
            _ => true,
        }
    }

    /// Lines of nothing but packed data.
    fn packed(&mut self) {
        let Some(range) = PACKED.as_ref().and_then(|p| p.captures(self.line)).and_then(|c| c.get(1)).map(|m| m.range()) else { return };
        let has = |is: fn(&u8) -> bool| self.text(range.clone()).bytes().any(|b| is(&b));
        let digits = self.text(range.clone()).bytes().filter(u8::is_ascii_digit).count();
        if digits >= 3 && has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) {
            self.found.push(range);
        }
    }

    /// What is secret whatever it is called.
    fn sure(&mut self) {
        let line = self.line;
        for caps in SURE.iter().flat_map(|s| s.captures_iter(line)) {
            let Some(found) = caps.iter().skip(1).flatten().next() else { continue };
            // `sk-fading-circle` and `bearer authentication` are words.
            let is_words = (caps.name("token").is_some() || caps.name("bearer").is_some()) && is_plain(found.as_str());
            let is_filled = REFERENCE.as_ref().is_some_and(|r| r.is_match(found.as_str()));
            if !is_words && !is_filled && !is_nothing(found.as_str()) {
                self.found.push(found.range());
            }
        }
        for m in WORDS.iter().flat_map(|w| w.find_iter(line)) {
            let alone = |c: Option<char>| c.is_none_or(|c| matches!(c, '"' | '\'' | '`' | '=' | ':'));
            let (before, after) = (self.text(0..m.start()).trim_end(), self.rest(m.end()).trim_start());
            let words = || m.as_str().split(' ');
            let is_sentence = words().any(|w| ["the", "are", "for", "and", "from", "was", "has", "not", "but", "should", "because"].contains(&w));
            let is_filler = 2 * words().collect::<BTreeSet<_>>().len() <= words().count();
            if !is_sentence
                && !is_filler
                && words().count() % 3 == 0
                && alone(before.chars().next_back())
                && alone(after.chars().next())
                && !before.is_empty()
            {
                self.found.push(m.range());
            }
        }
        self.addresses();
    }

    /// What follows the words of a command, such as `sshpass -p`.
    fn said(&mut self, from: usize) {
        let rest = self.rest(from);
        for caps in SAID.iter().flat_map(|s| s.captures_iter(rest)) {
            let start = |name: &str| caps.name(name).map(|m| from + m.start());
            let name = Named { text: "", start: 0, says: Says::Secret, many: false, quoted: false };
            let in_comment = self.place == Place::Code && self.line.trim_start().starts_with(['/', '*', '#']);
            let groups = ["text", "login", "cookie", "colon", "piped", "percent", "slash", "word"];
            let Some((group, at)) = groups.into_iter().find_map(|g| start(g).map(|at| (g, at))).filter(|_| !in_comment) else { continue };
            let mut value = if let Some(quoted) = self.quoted(at) {
                self.in_quotes(quoted)
            } else {
                let len = self.rest(at).find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ';'));
                Value::bare(at..len.map_or(self.line.len(), |len| at + len))
            };
            let text = self.text(value.range.clone());
            // What goes before the password, and what after it.
            let (mark, end) = match group {
                "login" | "colon" => (Some(':'), None),
                "cookie" => (Some('='), None),
                "percent" => (Some('%'), None),
                "slash" => (Some('/'), Some('@')),
                _ => (None, None),
            };
            if let Some(mark) = mark {
                let Some((user, password)) = text.split_once(mark) else { continue };
                value.range.start += user.len() + 1;
                value.range.end = value.range.start + end.and_then(|e| password.find(e)).unwrap_or(password.len());
            } else if text.chars().all(|c| c.is_ascii_digit() || c == ':') && text.contains(':') || text.starts_with(['-', '/']) {
                // Ports, as `docker run mysql -p3306:3306` has them, and what a command is told next.
                continue;
            }
            if REFERENCE.as_ref().is_some_and(|r| r.is_match(self.text(value.range.clone()))) {
                continue;
            }
            self.take(value, name, None);
        }
    }

    /// The passwords and keys that calls take in their place, as `new PDO($dsn, "me", "plum")` does.
    fn calls(&mut self, from: usize) {
        let rest = self.rest(from);
        for caps in CALLS.iter().flat_map(|c| c.captures_iter(rest)) {
            let Some(open) = caps.get(0).map(|m| from + m.end()) else { continue };
            let before = ["first", "second", "third"].into_iter().take_while(|g| caps.name(g).is_none()).count();
            let at = (0..before).try_fold(open, |at, _| self.next_argument(at)).map(|at| self.skip(at));
            // What a call makes of it, as in `GetBytes("plum")`.
            let inner = |at: usize| self.rest(at).find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.'))).map(|len| at + len);
            let at = at.map(|at| inner(at).filter(|end| *end > at && self.rest(*end).starts_with('(')).map_or(at, |end| end + 1));
            if let Some(quoted) = at.and_then(|at| self.quoted(at)) {
                let value = self.in_quotes(quoted);
                self.take(value, Named { text: "", start: 0, says: Says::Secret, many: false, quoted: true }, None);
            }
        }
    }

    /// Where the argument after the one at `at` starts, if there is one.
    fn next_argument(&self, at: usize) -> Option<usize> {
        let (mut quote, mut deep) = (None, 0);
        for (i, c) in self.rest(at).char_indices() {
            match (c, quote) {
                (c, Some(q)) => quote = Some(q).filter(|q| *q != c),
                ('"' | '\'' | '`', None) => quote = Some(c),
                ('(' | '[' | '{', None) => deep += 1,
                (')' | ']' | '}', None) if deep == 0 => return None,
                (')' | ']' | '}', None) => deep -= 1,
                (',', None) if deep == 0 => return Some(at + i + 1),
                _ => {}
            }
        }
        None
    }

    /// The values that commands such as `fly secrets set` keep as secrets.
    fn kept(&mut self, from: usize) {
        let Some(found) = KEEPS.as_ref().and_then(|k| k.find(self.rest(from))) else { return };
        for word in self.words(from + found.end()).collect::<Vec<_>>() {
            let text = self.text(word.clone());
            let text = text.strip_prefix("--from-literal=").unwrap_or(text);
            if let Some((name, _)) = text.split_once('=').filter(|(name, _)| is_word(name) && !name.starts_with('-')) {
                let value = self.unquoted(word.end - text.len() + name.len() + 1..word.end);
                self.take(Value::bare(value), Named { text: "", start: 0, says: Says::Secret, many: false, quoted: false }, None);
            }
        }
    }

    /// The passwords in addresses: all up to the last `@`, as some hold one themselves.
    fn addresses(&mut self) {
        const LONGEST: usize = 2000;
        for (i, _) in self.line.match_indices("://") {
            let start = i + 3;
            let ends = |(i, c): &(usize, char)| *i > LONGEST || c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>');
            let len = self.rest(start).char_indices().find(ends).map_or(self.line.len() - start, |(i, _)| i);
            let text = self.text(start..start + len);
            let host = text.split(['/', '?', '#']).next().unwrap_or_default();
            let (user, password) = text.split_once(':').unwrap_or((text, ""));
            let is_port = host.len() > user.len() && text.get(user.len() + 1..host.len()).is_some_and(|p| p.bytes().all(|b| b.is_ascii_digit()));
            let range = if user.contains(['/', '?', '#', '@']) || password.is_empty() {
                // A token in place of a name.
                let Some(len) = host.find('@').filter(|len| *len >= 16) else { continue };
                start..start + len
            } else {
                let path = password.split('?').next().unwrap_or_default();
                let Some(len) = path.rfind('@').or(password.rfind('@')).filter(|_| !is_port) else { continue };
                start + user.len() + 1..start + user.len() + 1 + len
            };
            let name = Named { text: "", start: 0, says: Says::Secret, many: false, quoted: false };
            self.take(Value::bare(range), name, Some('"'));
        }
    }
}

/// The name of something in `name: DB_PASSWORD`.
fn is_pair_name(name: &str) -> bool {
    ["name", "key", "parameterkey", "variable", "env"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// The longest head of a table.
pub(crate) const HEAD: usize = 4096;

/// The head of a table that names secrets, as `name,url,username,password` of a list of logins or
/// `| user | password |` of the output of a database.
fn table_head(line: &str) -> Option<State> {
    if line.len() > HEAD {
        return None;
    }
    let sep = b"|\t;,".iter().copied().find(|sep| line.as_bytes().contains(sep))?;
    let cells = cells_of(line, sep);
    let name = |cell: &Range<usize>| line.get(cell.clone()).unwrap_or_default().trim().trim_matches('"');
    let is_name = |cell: &Range<usize>| {
        let name = name(cell);
        !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.'))
    };
    // A sentence has a space behind its commas.
    let spaced = matches!(sep, b',' | b';') && line.as_bytes().windows(2).any(|pair| pair == [sep, b' ']);
    if spaced || cells.len() < 2 || !cells.iter().all(is_name) {
        return None;
    }
    let is_secret = |cell: &Range<usize>| names::of(name(cell), Place::Config).is_some_and(|n| n.says == Says::Secret);
    let secret = cells.iter().enumerate().take(64).filter(|(_, cell)| is_secret(cell)).fold(0, |bits, (i, _)| bits | (1 << i));
    let count = u8::try_from(cells.len()).ok()?;
    (secret != 0).then_some(State::Column { secret, cells: count, sep })
}

/// The cells of a row of a table, between `sep`. One in double quotes may hold it, and `| a | b |` has none
/// before its first line and after its last.
fn cells_of(line: &str, sep: u8) -> Vec<Range<usize>> {
    let (mut cells, mut start, mut quoted) = (Vec::new(), 0, false);
    for (i, b) in line.bytes().enumerate() {
        if b == b'"' && sep != b'|' {
            quoted = !quoted;
        } else if b == sep && !quoted {
            cells.push(start..i);
            start = i + 1;
        }
    }
    cells.push(start..line.len());
    let empty = |cell: Option<&Range<usize>>| cell.is_some_and(|c| line.get(c.clone()).is_some_and(|t| t.trim().is_empty()));
    if sep == b'|' && empty(cells.last()) && line.trim_end().ends_with('|') {
        cells.pop();
    }
    if sep == b'|' && empty(cells.first()) && line.trim_start().starts_with('|') {
        cells.remove(0);
    }
    cells
}

/// Whether a name after `before` begins an entry of a list: it stands first or after a comma.
fn is_entry(before: &str) -> bool {
    let before = before.trim_end();
    before.is_empty() || before.ends_with(',')
}

/// How an Authorization header says what follows.
fn is_scheme(word: &str) -> bool {
    ["basic", "bearer", "token", "digest", "apikey", "negotiate"].iter().any(|s| word.eq_ignore_ascii_case(s))
}

/// The bracket that is still open at the end of `text`.
fn open_bracket(text: &str) -> Option<char> {
    let (mut open, mut quote) = (Vec::new(), None);
    for c in text.chars() {
        match (c, quote) {
            (c, Some(q)) if c == q => quote = None,
            (_, Some(_)) => {}
            ('"' | '\'' | '`', None) => quote = Some(c),
            ('(' | '[' | '{', None) => open.push(c),
            (')' | ']' | '}', None) => drop(open.pop()),
            _ => {}
        }
    }
    open.pop()
}

/// Base64, as Kubernetes keeps secrets: with `=` at its end, or long with capitals, small letters and
/// digits.
fn is_coded(text: &str) -> bool {
    let body = text.trim_end_matches('=');
    let has = |is: fn(&u8) -> bool| body.bytes().any(|b| is(&b));
    let mixed = text.len() >= 12 && has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit);
    text.len() >= 4
        && text.len().is_multiple_of(4)
        && text.len() - body.len() <= 2
        && body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
        && (body.len() < text.len() || mixed)
}

/// `key` and `token`, which are secrets below some names.
fn is_key(name: &str) -> bool {
    ["key", "token"].iter().any(|k| name.eq_ignore_ascii_case(k))
}

/// The word that ends a `<<EOF`: capitals, digits and `_`.
fn is_end_word(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_uppercase()) && text.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// What comes with such a name: `value: plum`.
fn is_value(name: &str) -> bool {
    ["value", "default", "content", "parametervalue", "defaultvalue", "default_value", "stringvalue"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// A word that stands for nothing, or marks in place of a text.
fn is_nothing(value: &str) -> bool {
    const NOTHING: &[&str] = &[
        "true",
        "false",
        "null",
        "none",
        "nil",
        "undefined",
        "yes",
        "no",
        "on",
        "off",
        "~",
        "\\",
        "write",
        "read",
        "inherit",
        "include",
        "omit",
        "same-origin",
    ];
    // `[FILTERED]` and `(sensitive value)`, which say that it is not shown.
    let within = |open, close| value.strip_prefix(open).and_then(|v| v.strip_suffix(close));
    let is_note = within('[', ']').is_some_and(|v| v.len() > 2 && v.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
        || within('(', ')').is_some_and(|v| v.contains(' '));
    is_note
        || NOTHING.iter().any(|n| value.eq_ignore_ascii_case(n))
        || value.chars().all(|c| matches!(c, '*' | '.' | '\u{2022}' | '\u{2026}' | ')' | ']' | '}'))
}

fn is_number(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_digit()) && value.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '_' | '%'))
}

/// What a value is like, as tables and lists of options say it.
fn is_type(value: &str) -> bool {
    const TYPES: &[&str] = &[
        "string", "str", "text", "varchar", "number", "int", "integer", "boolean", "bool", "object", "array", "any", "bytes", "required", "optional",
        "-", "\u{2013}", "\u{2014}",
    ];
    let word = value.trim_matches(['`', ',', '.', '?', '*', '&', '(', ')']);
    TYPES.iter().any(|t| word.eq_ignore_ascii_case(t)) || TYPES.contains(&value) || TYPED.as_ref().is_some_and(|t| t.is_match(word))
}

/// A sentence, as opposed to a pass phrase: it has words that only hold others together.
fn is_prose(text: &str) -> bool {
    const SMALL: &[&str] = &[
        "a", "an", "the", "is", "are", "was", "be", "must", "should", "can", "cannot", "not", "your", "you", "please", "enter", "for", "of", "to",
        "with", "in", "at", "from", "this", "that", "it", "if", "when", "and", "or", "used", "has", "have", "will", "by", "which", "too",
    ];
    let small = |w: &str| SMALL.iter().any(|s| w.trim_matches(|c: char| !c.is_alphabetic()).eq_ignore_ascii_case(s));
    text.split_whitespace().nth(2).is_some() && text.split_whitespace().any(small)
}

/// What a value has to be, as `required|min:8|confirmed` says.
fn is_rules(text: &str) -> bool {
    const RULES: &[&str] = &["required", "nullable", "sometimes", "confirmed", "string", "min", "max", "between", "regex"];
    let rules: Vec<&str> = text.split('|').collect();
    let is_rule = |rule: &&str| {
        let word = rule.split_once(':').map_or(*rule, |(word, _)| word);
        !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    };
    rules.len() > 1 && rules.iter().all(is_rule) && rules.iter().any(|r| RULES.contains(&r.split_once(':').map_or(*r, |(word, _)| word)))
}

/// Words that were put together, such as `user-session-key` and `myAccessToken`.
fn is_plain(value: &str) -> bool {
    let words = names::words(value);
    let letters: usize = words.iter().map(String::len).sum();
    !value.contains(|c: char| c.is_ascii_digit()) && words.iter().all(|w| w.len() <= 14) && letters >= 3 * words.len()
}

/// A line between the first and the last one of a private key.
fn is_of_key(line: &str) -> bool {
    let text = line.trim().trim_end_matches("\\n").trim_matches(['"', '\'', '`', '+', '-', ',', '|', '>', '\\', '*', '#', ' ']);
    text.starts_with("Proc-Type:")
        || text.starts_with("DEK-Info:")
        || text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// No order in it: capitals, small letters and digits, or nothing but the digits of a long number.
fn is_random(value: &str) -> bool {
    let digits = value.strip_prefix("0x").unwrap_or(value);
    if digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        // An address of forty digits is public.
        return digits.len() >= 32 && !(value.starts_with("0x") && digits.len() == 40);
    }
    let has = |is: fn(&u8) -> bool| value.bytes().any(|b| is(&b));
    let parts = value.split(['/', '.', '-']).map(str::len).max().unwrap_or(0);
    has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit) && parts >= 12
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patterns_are_well_formed() {
        let all = [
            &HINT, &NAME, &SIGN, &TYPE, &MADE, &SURE, &SAID, &PACKED, &WORDS, &RANDOM, &VERSION, &FILLED, &TYPED, &REFERENCE, &ELSEWHERE, &FALLBACK,
            &CALLS, &KEEPS, &CMDLET, &TAG, &ATTRIBUTE, &ANOTHER,
        ];
        assert!(all.iter().all(|p| p.is_some()));
    }

    #[test]
    fn heads_of_tables_say_which_cells_are_secret() {
        let column = |secret, cells, sep| Some(State::Column { secret, cells, sep });
        for (line, head) in [
            ("name,url,username,password", column(0b1000, 4, b',')),
            ("| user | password |", column(0b10, 2, b'|')),
            ("password\tuser", column(0b1, 2, b'\t')),
            ("token\tuser", None),
            ("\"id\";\"pass, word\"", None),
            ("id,name", None),
            ("We keep the user, the password and the token.", None),
            ("password", None),
        ] {
            assert_eq!(table_head(line), head, "{line}");
        }
        assert_eq!(table_head(&format!("password,{}", "a,".repeat(3000))), None);
    }
}
