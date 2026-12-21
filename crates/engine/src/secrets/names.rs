//! What the name of a value says about it.

use super::Place;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Says {
    /// The value is a secret.
    Secret,
    /// The name is an everyday word as well, such as token or seed: the value has to look like one.
    Perhaps,
    /// What a Kubernetes secret holds under `data`: it is one where it is written in Base64.
    Coded,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Name {
    pub says: Says,
    /// It stands for more than one, such as `passwords` or `api_keys`.
    pub many: bool,
}

/// Words with one of these endings are secrets. `PGPASSWORD` is one word like `password`.
const ENDINGS: &[&str] = &[
    "password",
    "passwords",
    "passwd",
    "passphrase",
    "passcode",
    "pwd",
    "psk",
    "secret",
    "secrets",
    "credential",
    "credentials",
    "creds",
    "apikey",
    "apikeys",
    "authkey",
    "secretkey",
    "privatekey",
    "accesskey",
    "masterkey",
    "signingkey",
    "encryptionkey",
    "apitoken",
    "authtoken",
    "accesstoken",
];
/// The same, where nothing follows: `SSHPASS` and `ROOTPW`.
const LAST: &[&str] = &["pass", "pw"];
/// Words that only end like one.
const ORDINARY: &[&str] =
    &["compass", "bypass", "trespass", "encompass", "surpass", "overpass", "underpass", "onepass", "multipass", "subpass", "getpass"];
/// What passes in a program are made of, and the keys of a map.
const PASSES: &[&str] = &[
    "render", "shadow", "depth", "blur", "bloom", "first", "second", "single", "multi", "low", "high", "band", "compute", "light", "blit", "state",
    "copy",
];

/// Whose pass is none of those, also in a program.
const USERS: &[&str] = &[
    "db", "database", "sql", "mysql", "pg", "postgres", "redis", "user", "admin", "root", "login", "auth", "basic", "http", "proxy", "ftp", "ssh",
    "smtp", "mail", "email", "wifi", "app", "my",
];

/// Secrets where values stand, and everyday words in programs.
const EVERYDAY: &[&str] =
    &["token", "tokens", "auth", "cookie", "jwt", "dsn", "otp", "totp", "pin", "salt", "seed", "signature", "pw", "pass", "bearer", "mnemonic"];

/// A key of one of these is a secret.
const KEYS: &[&str] = &[
    "api",
    "secret",
    "private",
    "access",
    "auth",
    "encryption",
    "encrypt",
    "signing",
    "master",
    "license",
    "shared",
    "jwt",
    "hmac",
    "aes",
    "rsa",
    "ssh",
    "deploy",
    "deployer",
    "consumer",
    "subscription",
    "wallet",
    "vault",
    "preshared",
    "wep",
];
/// A key or token of one of these mostly is, but `sessionKey` may be the name of something too.
const SERVICES: &[&str] = &[
    "sign",
    "account",
    "storage",
    "service",
    "app",
    "application",
    "client",
    "server",
    "session",
    "admin",
    "root",
    "refresh",
    "bearer",
    "bot",
    "csrf",
    "id",
    "webhook",
    "github",
    "gitlab",
    "slack",
    "npm",
    "openai",
    "anthropic",
    "stripe",
    "twilio",
    "sendgrid",
    "mailgun",
    "google",
    "maps",
    "azure",
    "aws",
    "gemini",
    "mistral",
    "groq",
    "datadog",
    "sentry",
    "firebase",
    "supabase",
    "cloudflare",
    "telegram",
    "discord",
    "crypto",
    "cipher",
];

/// What is said about a secret, not the secret.
const ABOUT: &[&str] = &[
    "length",
    "len",
    "min",
    "max",
    "count",
    "limit",
    "size",
    "ttl",
    "expiry",
    "expires",
    "expiration",
    "timeout",
    "type",
    "name",
    "path",
    "file",
    "dir",
    "url",
    "uri",
    "field",
    "policy",
    "format",
    "version",
    "enabled",
    "required",
    "hint",
    "label",
    "header",
    "algorithm",
    "alg",
    "rounds",
    "cost",
    "column",
    "index",
    "prefix",
    "class",
    "placeholder",
    "manager",
    "error",
    "exception",
    "strength",
    "reset",
    "endpoint",
    "issuer",
    "audience",
    "input",
    "selector",
    "element",
    "button",
    "screen",
    "view",
    "page",
    "form",
    "link",
    "route",
    "event",
    "action",
    "message",
    "text",
    "title",
    "description",
    "help",
    "icon",
    "mode",
    "status",
    "state",
    "scope",
    "scopes",
    "store",
    "kind",
    "source",
    "ref",
    "external",
    "provider",
    "driver",
    "target",
    "regex",
    "management",
    "encoder",
    "hasher",
    "validator",
    "generator",
    "handler",
    "helper",
    "service",
    "settings",
    "options",
    "rules",
    "request",
    "response",
    "stdin",
    "fd",
    "env",
    "prompt",
    "command",
];
/// What may follow a name that still means the same.
const ENDS: &[&str] =
    &["base", "value", "val", "str", "string", "raw", "hex", "data", "old", "new", "current", "default", "prod", "dev", "test", "staging"];

/// The words a name is made of, in small letters: `AWS_SecretKey2` is aws, secret and key.
pub(super) fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut open = false;
    let letters: Vec<char> = name.chars().collect();
    for (i, c) in letters.iter().enumerate() {
        if !c.is_alphabetic() {
            open = false;
            continue;
        }
        let before = i.checked_sub(1).and_then(|i| letters.get(i));
        let after = letters.get(i + 1);
        // `apiKey` and `APIKey` both end a word before the K.
        let hump = c.is_uppercase() && before.is_some_and(|b| b.is_lowercase() || b.is_uppercase() && after.is_some_and(|a| a.is_lowercase()));
        if !open || hump {
            words.push(String::new());
        }
        open = true;
        words.last_mut().into_iter().for_each(|word| word.extend(c.to_lowercase()));
    }
    words
}

/// Whether this only says something about what it belongs to: `type`, `max_length`, `validators`.
pub(super) fn is_about(name: &str) -> bool {
    words(name).last().is_some_and(|w| about(w))
}

fn about(word: &str) -> bool {
    ABOUT.contains(&word) || word.strip_suffix('s').is_some_and(|w| ABOUT.contains(&w))
}

/// What `name` says about its value. `None`: that it is none of our business.
pub(super) fn of(name: &str, place: Place) -> Option<Name> {
    match name {
        "data" if place == Place::Config => return Some(Name { says: Says::Coded, many: true }),
        "stringData" if place == Place::Config => return Some(Name { says: Says::Secret, many: true }),
        _ => {}
    }
    // `db.password` is a password and `secrets.yaml` is a file: the last part tells, and the one
    // before it of `jwt.key`.
    let mut parts = name.rsplit('.').peekable();
    let mut all = Vec::new();
    while let Some(part) = parts.next() {
        all = words(part);
        while all.last().is_some_and(|w| ENDS.contains(&w.as_str())) {
            all.pop();
        }
        if matches!(all.first().map(String::as_str), Some("key" | "keys" | "token" | "tokens"))
            && let Some(before) = parts.peek()
        {
            all.splice(0..0, words(before));
        }
        if !all.is_empty() {
            break;
        }
    }
    let mut words: Vec<&str> = all.iter().map(String::as_str).collect();
    // The id of an access key is of no use to others without the key, and still nobody's business.
    if let [.., "key", "id"] = words.as_slice() {
        words.pop();
    }
    let (last, before) = words.split_last()?;
    let in_code = place == Place::Code;
    let is = |says: Says| Some(Name { says, many: last.ends_with('s') && !last.ends_with("ss") });
    let has = |list: &[&str]| before.iter().any(|w| list.contains(w));
    // Who knows the address of a webhook can write to it.
    if words.contains(&"webhook") && matches!(*last, "webhook" | "url" | "uri") {
        return is(Says::Secret);
    }
    // How many tokens a model was given or gave: `prompt_tokens`, `max_tokens`.
    let counted = ["prompt", "completion", "input", "output", "total", "max", "cached", "reasoning"];
    if about(last) || matches!(*last, "token" | "tokens") && has(&counted) {
        return None;
    }
    let ends = |w: &str, list: &[&str]| list.iter().any(|e| w.ends_with(e)) && !ORDINARY.contains(&w);
    if words.iter().any(|w| ends(w, ENDINGS))
        || *last == "authorization"
        || *last == "phrase" && has(&["seed", "recovery", "pass"])
        || last.len() > 4 && ends(last, LAST)
        || *last == "pass" && !before.is_empty() && !has(PASSES) && (!in_code || has(USERS))
    {
        return is(Says::Secret);
    }
    // `signing_key`, and `SIGNINGKEY` in one word.
    let key = last.strip_suffix('s').unwrap_or(last).strip_suffix("key");
    let of = |list: &[&str]| has(list) || key.is_some_and(|stem| stem.len() > 2 && list.iter().any(|l| stem.ends_with(l)));
    // Keys that may be shown, as those of `ssh_authorized_keys` and `known_hosts` are.
    if has(&["public", "authorized", "known"]) {
        return None;
    }
    if key.is_some() || matches!(*last, "token" | "tokens") {
        if place == Place::Env || of(KEYS) {
            return is(Says::Secret);
        }
        if of(SERVICES) {
            return is(if in_code { Says::Perhaps } else { Says::Secret });
        }
    }
    if in_code {
        // `key = Encoding.UTF8.GetBytes("…")`, but not `cache_key`.
        let alone = *last == "key" && before.is_empty();
        return (alone || matches!(*last, "token" | "jwt" | "pass" | "salt")).then_some(Name { says: Says::Perhaps, many: false });
    }
    let short = match *last {
        // A personal access token, a secret key, and the start of a cipher.
        "pat" => has(SERVICES) || place == Place::Env,
        "sk" => !before.is_empty(),
        "iv" => has(KEYS) || has(SERVICES),
        _ => false,
    };
    if short {
        return is(Says::Secret);
    }
    (EVERYDAY.contains(last) && !has(PASSES) || last.ends_with("token")).then_some(())?;
    is(Says::Perhaps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fall_into_words() {
        assert_eq!(words("AWS_SecretKey2"), ["aws", "secret", "key"]);
        assert_eq!(words("APIKey"), ["api", "key"]);
        assert_eq!(words("--db-password"), ["db", "password"]);
        assert_eq!(words("42"), [""; 0]);
    }

    #[test]
    fn a_name_tells_whether_its_value_is_a_secret() {
        let secret = "PGPASSWORD SSHPASS DBPASSWORD SMTPPASS ADMINPASSWORD REDISPASSWORD ROOTPW LDAP_BINDPW SECRETACCESSKEY MASTERKEY GITHUB_PAT \
            STRIPE_SK ENCRYPTION_IV db.password password_old SECRET_KEY_BASE AWS_ACCESS_KEY_ID SLACK_WEBHOOK_URL SEED_PHRASE api-keys user_pass \
            psk PresharedKey wep_key0 jwt.key stripe.api.key signing.keyId stringData";
        let perhaps = "token jwt pin seed cookie";
        let nothing = "PORT password_length TOKEN_TTL publicKey public_key_token bypass renderPass keyboard key monkey secretName tokenizer author \
            maxTokens prompt_tokens ssh_authorized_keys PASSWORD_VALIDATORS getpass cache.key.prefix message.key";
        let coded = "data";
        for (names, says) in [(secret, Some(Says::Secret)), (perhaps, Some(Says::Perhaps)), (nothing, None), (coded, Some(Says::Coded))] {
            for name in names.split_whitespace() {
                assert_eq!(of(name, Place::Config).map(|n| n.says), says, "{name}");
            }
        }
        // Programs have many tokens and keys of other kinds.
        for (name, says) in [
            ("sessionKey", Some(Says::Perhaps)),
            ("token", Some(Says::Perhaps)),
            ("cookie", None),
            ("check_pass", Some(Says::Perhaps)),
            ("data", None),
        ] {
            assert_eq!(of(name, Place::Code).map(|n| n.says), says, "{name}");
        }
    }
}
