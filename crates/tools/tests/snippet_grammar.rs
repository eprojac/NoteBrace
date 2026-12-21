//! The corners of the snippet language: what each body gives, and where its stops are.

use notebrace_tools::snippet::{Context, parse};

/// `text` and the stops as `number:range,range`; `V` is "a b", `E` is empty, `N` is not known.
fn expanded(body: &str) -> Result<String, String> {
    let vars = [("V", "a b"), ("E", "")].map(|(name, value)| (name.to_string(), value.to_string())).into();
    let expansion = parse(body)?.expand(&Context { vars, indent: String::new(), tab: "    ".to_string() });
    let stops = expansion.stops.iter().map(|stop| {
        let ranges: Vec<String> = stop.ranges.iter().map(|range| format!("{}..{}", range.start, range.end)).collect();
        format!(" {}:{}", stop.number, ranges.join(","))
    });
    Ok(format!("{:?}{}", expansion.text, stops.collect::<String>()))
}

#[test]
fn every_body_gives_its_text_and_stops() {
    for (body, expected) in [
        ("", r#""" 0:0..0"#),
        ("$", r#""$" 0:1..1"#),
        ("$$", r#""$$" 0:2..2"#),
        ("$-1 $ 1", r#""$-1 $ 1" 0:7..7"#),
        ("a\\", r#""a\\" 0:2..2"#),
        ("{}}\\}\\$1", r#""{}}}$1" 0:6..6"#),
        ("$1", r#""" 1:0..0 0:0..0"#),
        ("$10$01", r#""" 1:0..0 10:0..0 0:0..0"#),
        ("${1:a}}", r#""a}" 1:0..1 0:2..2"#),
        ("${1:\\}}${2:a\\$b}", r#""}a$b" 1:0..1 2:1..4 0:4..4"#),
        ("${1:é日🙂}$1", r#""é日🙂é日🙂" 1:0..9,9..18 0:18..18"#),
        ("$1${1:b}", r#""bb" 1:1..2,0..1 0:2..2"#),
        ("${1:a}${1:b}", r#""aa" 1:0..1,1..2 0:2..2"#),
        ("${1:a$1b}", r#""ab" 1:0..2 0:2..2"#),
        ("${1:$2}${2:$1}", r#""" 1:0..0 2:0..0,0..0 0:0..0"#),
        ("${1:${2:x}}$2", r#""xx" 1:0..1 2:0..1,1..2 0:2..2"#),
        ("${0:end}", r#""end" 0:0..3"#),
        ("$1 $0 ${0:x}", r#"" x x" 1:0..0 0:3..4,1..2"#),
        ("${1||}", r#""" 1:0..0 0:0..0"#),
        ("${1|a\\,b,c\\|d|}", r#""a,b" 1:0..3 0:3..3"#),
        ("\ta\n\tb$0", r#""    a\n    b" 0:11..11"#),
        ("$V$Vx${V}x", r#""a ba bx" 0:7..7"#),
        ("${N:def}${E:def}${V:x}$N", r#""defdefa b" 0:9..9"#),
        ("${V/a/b/}${V/a/\\//}", r#""b b/ b" 0:6..6"#),
        ("${V/(a)/[$1]/g}", r#""[a] b" 0:5..5"#),
        ("${V/(z)?a/${1:?y:n}/}", r#""n b" 0:3..3"#),
        ("${V/(a)/${1:+y}${1:-n}/}", r#""ya b" 0:4..4"#),
        ("${1/(.*)/${1:/upcase}/}${1:abc}", r#""ABCabc" 1:3..6 0:6..6"#),
        ("${1:a}/b/", r#""a/b/" 1:0..1 0:4..4"#),
        ("${1/^/x/}", r#""x" 0:1..1"#),
        ("${1|a\\b|}", r#""a\\b" 1:0..3 0:3..3"#),
        ("${1:a\nb} ${1/a.b/x/s}", r#""a\nb x" 1:0..3 0:5..5"#),
        ("${V/a \\s b/x/x}", r#""x" 0:1..1"#),
        ("${V/ /\\n\\t\\.$/}", r#""a\n\t.$b" 0:6..6"#),
        ("${V/(a)/${1:+\\t}/}", r#""\t b" 0:3..3"#),
    ] {
        assert_eq!(expanded(body).as_deref(), Ok(expected), "{body:?}");
    }
}

#[test]
fn a_group_is_written_in_the_style_that_is_asked_for() {
    for (style, expected) in [
        ("upcase", "MY BIG_FILE"),
        ("downcase", "my big_file"),
        ("capitalize", "My big_file"),
        ("camelcase", "myBigFile"),
        ("pascalcase", "MyBigFile"),
        ("snakecase", "my_big_file"),
        ("kebabcase", "my-big-file"),
    ] {
        let body = format!("${{1:my big_file}}|${{1/(.+)/${{1:/{style}}}/}}");
        assert_eq!(expanded(&body).unwrap().split('"').nth(1), Some(format!("my big_file|{expected}").as_str()), "{style}");
        let none = format!("${{V/(x)?a/[${{1:/{style}}}]/}}");
        assert_eq!(expanded(&none).unwrap(), r#""[] b" 0:4..4"#, "{style} of a group that matched nothing");
    }
}

#[test]
fn broken_bodies_are_refused_with_a_place() {
    for body in
        ["${1", "${1:", "${1:a", "${", "${}", "${ 1}", "${1|a,b}", "$99999999999", "${V/a/b", "${V/(/x/}", "${V/(?=a)/x/}", "é\n${2:$1", "${1:${2}"]
    {
        let error = expanded(body).unwrap_err();
        assert!(error.starts_with(if body.contains('\n') { "Line 2, column " } else { "Line 1, column " }), "{body:?}: {error}");
    }
}
