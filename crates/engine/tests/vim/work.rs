//! A day of work in code with the keys of Vim, as someone does it who has used them for years: what the
//! text and the cursor are after the keys. Every row ends in normal mode.

use super::*;

/// Runs the rows in Rust code, and names every one that came out otherwise.
fn day(rows: &[(&str, &str, &str)]) {
    let wrong: Vec<String> = rows
        .iter()
        .filter_map(|(before, keys, after)| {
            let mut ed = vim_in("rust", before);
            ed.vi(keys);
            let (seen, mode) = (ed.marked(), ed.mode());
            (seen != *after || mode != VimMode::Normal).then(|| format!("{before:?} {keys:?}\n    wanted {after:?}\n    got    {seen:?} {mode:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{} of {} rows:\n{}", wrong.len(), rows.len(), wrong.join("\n"));
}

#[test]
fn moving_through_code() {
    day(&[
        ("fn |main() {}", "w", "fn main|() {}"),
        ("|let total = price * count;", "3w", "let total = |price * count;"),
        ("let total = price * cou|nt;", "b", "let total = price * |count;"),
        ("|foo.bar(x) + 1", "W", "foo.bar(x) |+ 1"),
        ("|foo.bar(x) + 1", "e", "fo|o.bar(x) + 1"),
        ("|foo.bar(x) + 1", "E", "foo.bar(x|) + 1"),
        ("foo.bar(x) + |1", "B", "foo.bar(x) |+ 1"),
        ("    let |x = 1;", "0", "|    let x = 1;"),
        ("|    let x = 1;", "^", "    |let x = 1;"),
        ("    let |x = 1;", "$", "    let x = 1|;"),
        ("fn a() {\n    b();\n|}", "gg", "|fn a() {\n    b();\n}"),
        ("|fn a() {\n    b();\n}", "G", "fn a() {\n    b();\n|}"),
        ("|fn a() {\n    b();\n}", "2G", "fn a() {\n    |b();\n}"),
        ("|fn a() {\n    b();\n}", ":2<cr>", "fn a() {\n    |b();\n}"),
        ("fn a() {}\n\n|fn b() {}\n\nfn c() {}", "}", "fn a() {}\n\nfn b() {}\n|\nfn c() {}"),
        ("fn a() {}\n\n|fn b() {}\n\nfn c() {}", "{", "fn a() {}\n|\nfn b() {}\n\nfn c() {}"),
        ("|if (a && (b or c)) {", "%", "if (a && (b or c)|) {"),
        ("if (a && (b or c)|) {", "%", "if |(a && (b or c)) {"),
        ("fn a() {\n    b();\n|}", "%", "fn a() |{\n    b();\n}"),
        ("let v = vec![1, |2, 3];", "%", "let v = vec!|[1, 2, 3];"),
        ("|fn main() {}", "f(", "fn main|() {}"),
        ("|call(a, b, c)", "t,", "call(|a, b, c)"),
        ("|call(a, b, c)", "f,;", "call(a, b|, c)"),
        ("|call(a, b, c)", "f,;,", "call(a|, b, c)"),
        ("|call(a, b, c)", "2f,", "call(a, b|, c)"),
        ("call(a, b|, c)", "F(", "call|(a, b, c)"),
        ("call(a, b|, c)", "T(", "call(|a, b, c)"),
    ]);
}

#[test]
fn searching_in_code() {
    let text = "let a = 1;\nlet b = a + 1;\nprint(a);";
    let at = |line: usize, col: usize| {
        let start: usize = text.split('\n').take(line).map(|l| l.len() + 1).sum();
        format!("{}|{}", &text[..start + col], &text[start + col..])
    };
    let counts = "let count = 0;\nlet counter = count;\nreturn count;";
    day(&[
        (&at(0, 0), "/a<cr>", &at(0, 4)),
        (&at(0, 0), "/a<cr>n", &at(1, 8)),
        (&at(0, 0), "/a<cr>nn", &at(2, 6)),
        (&at(0, 0), "/a<cr>nnn", &at(0, 4)),
        (&at(2, 0), "?a<cr>", &at(1, 8)),
        (&at(2, 0), "?a<cr>N", &at(2, 6)),
        (&at(2, 0), "/a<cr>N", &at(1, 8)),
        ("let |count = 0;\nlet counter = count;\nreturn count;", "*", "let count = 0;\nlet counter = |count;\nreturn count;"),
        ("let |count = 0;\nlet counter = count;\nreturn count;", "**", "let count = 0;\nlet counter = count;\nreturn |count;"),
        ("let |count = 0;\nlet counter = count;\nreturn count;", "***", counts.replacen("count", "|count", 1).as_str()),
        ("let count = 0;\nlet counter = count;\nreturn |count;", "#", "let count = 0;\nlet counter = |count;\nreturn count;"),
        ("let count = 0;\nlet counter = count;\nreturn |count;", "#n", "let |count = 0;\nlet counter = count;\nreturn count;"),
        ("|a1 b2 a3", "/a\\d<cr>", "a1 b2 |a3"),
        ("|let a = Foo;", "/foo<cr>", "|let a = Foo;"),
        ("|let a = Foo;", ":set ic<cr>/foo<cr>", "let a = |Foo;"),
        ("|let x = a + b;", "d/a<cr>", "|a + b;"),
        ("|one two three", "y/thr<cr>P", "one two| one two three"),
        // Search, change, and the same again at the next place.
        ("|foo = foo + foo;", "/foo<cr>cwbar<esc>n.n.", "ba|r = bar + bar;"),
        ("let |x = x + f(x);", "*Nciwy<esc>n.n.", "let y = y + f(|y);"),
    ]);
}

#[test]
fn changing_inside_and_around() {
    day(&[
        ("let s = \"ol|d\";", "ci\"new<esc>", "let s = \"ne|w\";"),
        ("|let s = \"old\";", "ci\"new<esc>", "let s = \"ne|w\";"),
        // Inside the quotes in the third of five brackets.
        ("f(1) + f(2) + f(\"t|wo\") + f(4) + f(5)", "ci\"3<esc>", "f(1) + f(2) + f(\"|3\") + f(4) + f(5)"),
        ("f(1) + f(2) + f(|3) + f(4) + f(5)", "ci(x<esc>", "f(1) + f(2) + f(|x) + f(4) + f(5)"),
        ("a(b(c(d(e(|x)))))", "3ci(z<esc>", "a(b(c(|z)))"),
        ("a(b(c(d(e(|x)))))", "2di(", "a(b(c(d(|))))"),
        ("v[i|dx + 1]", "di[", "v[|]"),
        ("let p = Point {|x: 1};", "ciBy: 2<esc>", "let p = Point {y: |2};"),
        ("let v = vec![|1, 2];", "ca[3<esc>", "let v = vec!|3;"),
        ("let v: Vec<St|ring>;", "ci<u8<esc>", "let v: Vec<u|8>;"),
        ("foo(a, |b)", "cibx<esc>", "foo(|x)"),
        ("call(\"a|b\", x)", "da\"", "call(|, x)"),
        ("let s = 'a|b';", "di'", "let s = '|';"),
        ("let s = `x |y`;", "yi`P", "let s = `x |yx y`;"),
        ("let h = \"<b>ol|d</b>\";", "citnew<esc>", "let h = \"<b>ne|w</b>\";"),
        ("let h = \"<p><b>ol|d</b></p>\";", "dat", "let h = \"<p>|</p>\";"),
        ("let h = \"<p><b>ol|d</b></p>\";", "2dit", "let h = \"<p>|</p>\";"),
        ("let |old_name = 1;", "ciwnew_name<esc>", "let new_nam|e = 1;"),
        ("call(a, |bb, c)", "daw", "call(a,|, c)"),
        ("let |x = 1;", "daw", "let |= 1;"),
        ("foo(|a.b.c) + 1", "ciWx<esc>", "|x + 1"),
        ("|foo bar", "yiwwviwp", "foo fo|o"),
        ("fn a() {\n    |old();\n}", "ci{new();<esc>", "fn a() {\n    new()|;\n}"),
        ("fn a() {\n    |x();\n}", "di{", "fn a() {\n|}"),
        ("|fn a() {}\n\nfn b() {\n}\n\nfn c() {}", "jjdap", "fn a() {}\n\n|fn c() {}"),
        // A function moves below the next one.
        ("|fn a() {\n}\n\nfn b() {\n}\n\nfn c() {\n}", "dap}p", "fn b() {\n}\n\n|fn a() {\n}\n\nfn c() {\n}"),
        ("    |x();\n    y();\n\nz();", ">ip", "        |x();\n        y();\n\nz();"),
        ("let |max = 1;", "gUiw", "let |MAX = 1;"),
        ("|LET X = 1;", "guu", "|let x = 1;"),
        ("|let x = 1;", "g~~", "|LET X = 1;"),
        ("|camel", "~~~", "CAM|el"),
    ]);
}

#[test]
fn changing_with_operators_and_motions() {
    day(&[
        ("let |x = 1;", "cwy<esc>", "let |y = 1;"),
        ("|foo bar", "cwbaz<esc>", "ba|z bar"),
        ("|  foo", "cwx<esc>", "|xfoo"),
        ("let x = |old();", "Cnew();<esc>", "let x = new()|;"),
        ("let x = |old();", "D", "let x =| "),
        ("let x = 1;\nlet |y = 2;\nlet z = 3;", "dd", "let x = 1;\n|let z = 3;"),
        ("|a\nb\nc\nd", "3dd", "|d"),
        ("a\n|b\nc\nd", "dj", "a\n|d"),
        ("a\nb\n|c\nd", "dk", "a\n|d"),
        ("a\n|b\nc", "dG", "|a"),
        ("a\n|b\nc", "dgg", "|c"),
        ("    let |x = 1;", "ccreturn 0;<esc>", "    return 0|;"),
        ("    let |x = 1;", "Sreturn 0;<esc>", "    return 0|;"),
        ("|x + 1", "sy<esc>", "|y + 1"),
        ("|abcdef", "3x", "|def"),
        ("abc|def", "X", "ab|def"),
        ("a |+ b", "r-", "a |- b"),
        ("|abc", "Rxy<esc>", "x|yc"),
        ("let x =\n    |1;", "kJ", "let x =| 1;"),
        ("|a(\n    b,\n    c,\n)", "4J", "a( b, c,|)"),
        ("|ab", "xp", "b|a"),
        ("|one\ntwo", "ddp", "two\n|one"),
        ("|let a = 1;", "yyp", "let a = 1;\n|let a = 1;"),
        ("|let a = 1;\nb", "Yp", "let a = 1;\n|let a = 1;\nb"),
        ("|foo(a, b);", "dt)", "|);"),
        ("|foo(a, b);", "ct,x<esc>", "|x, b);"),
        ("|foo(a, b);", "df,", "| b);"),
        ("|foo(a, b);", "yt;P", "foo(a, b|)foo(a, b);"),
        ("foo|(a, b)", "d%", "fo|o"),
        ("foo|(a, b)", "y%P", "foo(a, b|)(a, b)"),
        ("    let |x = 1;", "d0", "|x = 1;"),
        ("    let |x = 1;", "d^", "    |x = 1;"),
        ("let |x = 1;", "c$y = 2;<esc>", "let y = 2|;"),
        ("let |x = 1;", "y$$p", "let x = 1;x = 1|;"),
        ("|foo\nbar", "dw", "|\nbar"),
        ("one |two three", "d2w", "one| "),
        ("|x();\ny();", ">>", "    |x();\ny();"),
        ("fn a() {\n    if b {\n        |x();\n    }\n}", "<<", "fn a() {\n    if b {\n    |x();\n    }\n}"),
        ("|a\nb\nc", "3>>", "    |a\n    b\n    c"),
        ("|a\nb", ">j", "    |a\n    b"),
        ("fn a() {\n|x();\n}", "==", "fn a() {\n    |x();\n}"),
        ("fn a() {\n|x();\ny();\n}", "=j", "fn a() {\n    |x();\n    y();\n}"),
        ("fn a() {\n|x();\n}", ">i{", "fn a() {\n    |x();\n}"),
        ("|let a = 1;\nlet b = 2;\n\nlet c = 3;", "gcip", "|// let a = 1;\n// let b = 2;\n\nlet c = 3;"),
        ("|// let a = 1;", "gcc", "|let a = 1;"),
    ]);
}

#[test]
fn registers_and_putting() {
    day(&[
        ("|one\ntwo\nthree", "\"ayyj\"Ayyj\"ap", "one\ntwo\nthree\n|one\ntwo"),
        ("|one\ntwo", "yyj\"_ddP", "|one\none"),
        ("|one\ntwo", "yyjdd\"0P", "|one\none"),
        ("|one two", "\"byiww\"bP", "one on|etwo"),
        ("|one\ntwo", "\"ayiwj\"byiw\"aP\"bp", "one\nonetw|otwo"),
        ("|one two three", "dwwP", "two one| three"),
    ]);
}

#[test]
fn undo_redo_and_again() {
    day(&[
        ("|x", "3ihey <esc>", "hey hey hey| x"),
        ("|x", "3ihey <esc>u", "|x"),
        ("let |a = 1;", "ciwfoo<esc>wwciwbar<esc>uu", "let |a = 1;"),
        ("let |a = 1;", "ciwfoo<esc>wwciwbar<esc>uu<ctrl+r>", "let |foo = 1;"),
        ("|a\nb\nc", "A;<esc>j.j.", "a;\nb;\nc|;"),
        ("|foo foo foo", "ciwbar<esc>w.w.", "bar bar ba|r"),
        ("|abcdef", "x3.", "|ef"),
        ("|a b c d e f", "dw.", "|c d e f"),
        ("|a b c d e f", "2dw.", "|e f"),
        ("|a b c d e f", "dw3.", "|e f"),
        ("|a\nb\nc\nd", "dd..", "|d"),
        ("|x", "2ia<esc>.", "aa|aax"),
        // An insertion that closed a bracket by itself is done again the same.
        ("|x\ny", "A(<esc>j.", "x()\ny|()"),
        ("|foo\nbar", "A(1);<esc>j.", "foo(1);\nbar(1)|;"),
        ("|", "if(a)<esc>", "f(a|)"),
        ("|", "if(a<esc>", "f(|a)"),
        ("|x", "i\"<esc>", "|\"x"),
        ("|a\nb\nc", "A,<esc>jj.u", "a,\nb\n|c"),
    ]);
}

#[test]
fn selecting_and_working_on_it() {
    day(&[
        // In front of eight lines.
        ("|a\nb\nc\nd\ne\nf\ng\nh", "<ctrl+v>7jI// <esc>", "|// a\n// b\n// c\n// d\n// e\n// f\n// g\n// h"),
        ("|let a = 1\nlet b = 2\nlet c = 3", "<ctrl+v>2j$A;<esc>", "|let a = 1;\nlet b = 2;\nlet c = 3;"),
        ("|ab\ncd\nef", "<ctrl+v>jjd", "|b\nd\nf"),
        ("|abc\nabc\nabc", "<ctrl+v>2jlcX<esc>", "|Xc\nXc\nXc"),
        ("a|bc\nabc", "<ctrl+v>jlo<esc>", "a|bc\nabc"),
        ("|abc", "vlld", "|"),
        ("a\n|b\nc\nd", "Vjd", "a\n|d"),
        ("|one two", "vee~", "|ONE TWO"),
        ("|one two", "veU", "|ONE two"),
        ("|ONE two", "veu", "|one two"),
        ("|a\nb\nc", "VjJ", "a| b\nc"),
        ("|abc", "vlrx", "|xxc"),
        ("|foo bar", "yiwwvep", "foo fo|o"),
        ("|a\nb\nc", "Vj>", "    |a\n    b\nc"),
        ("|a\nb\nc", "Vj><esc>gv>", "        |a\n        b\nc"),
        ("|a\nb\nc", "Vj2>", "        |a\n        b\nc"),
        ("a|bcd", "vlohd", "|d"),
        ("a(b, |c)", "vi(d", "a(|)"),
        ("a(b, |c)", "va(d", "|a"),
        ("|a\nb\nc\nd\ne", "Vjj:d<cr>", "|d\ne"),
        ("|a\nb", "Vjgc", "|// a\n// b"),
        ("|one\ntwo\nthree", "Vjyjp", "one\ntwo\n|one\ntwo\nthree"),
        ("|a = 1\nbb = 2", "<ctrl+v>j$y", "|a = 1\nbb = 2"),
    ]);
}

#[test]
fn replacing_with_the_command_line() {
    let counts = "let count = 0;\ncount += 1;\n// count them\nreturn count;";
    day(&[
        // Renamed, but not in the remark.
        (&format!("|{counts}"), ":%s/count/total/gc<cr>yyny", "let total = 0;\ntotal += 1;\n// count them\n|return total;"),
        (&format!("|{counts}"), ":%s/count/total/g<cr>", "let total = 0;\ntotal += 1;\n// total them\n|return total;"),
        (&format!("|{counts}"), ":%s/count/total/gc<cr>ya", "let total = 0;\ntotal += 1;\n// total them\n|return total;"),
        ("|a a a", ":s/a/b/gc<cr>yq", "b |a a"),
        ("|a a\na a", ":s/a/b/<cr>", "|b a\na a"),
        ("|a a\na a", ":s/a/b/g<cr>", "|b b\na a"),
        ("|x\nx\nx\nx", ":2,3s/x/y/<cr>", "x\ny\n|y\nx"),
        ("|a\na\na", "Vj:s/a/b/<cr>", "b\n|b\na"),
        ("|Foo foo FOO", ":s/foo/x/gi<cr>", "|x x x"),
        ("|foo(a, b)", ":s/(\\(\\w\\+\\), \\(\\w\\+\\))/(\\2, \\1)/<cr>", "|foo(b, a)"),
        ("|let a = b;", ":s/\\w\\+/[&]/g<cr>", "|[let] [a] = [b];"),
        ("|x  \ny \nz", ":%s/ \\+$//<cr>", "x\n|y\nz"),
        ("|a\nb\nc\nd", ":2,3d<cr>", "a\n|d"),
        ("|a\nb\nc", ":d<cr>", "|b\nc"),
        ("|a\nb\nc", ":$d<cr>", "a\n|b"),
        ("|a\nb\nc", "jma:'a,$d<cr>", "|a"),
        ("|a\nb\nc\nd", ":3<cr>:.,$s/^/- /<cr>", "a\nb\n- c\n|- d"),
    ]);
}

#[test]
fn marks_and_jumps() {
    day(&[
        ("|a\nb\nc\nd", "majjj'a", "|a\nb\nc\nd"),
        ("a|bc\nd", "mbj`b", "a|bc\nd"),
        ("|a\nb\nc\nd", "jmajjd'a", "|a"),
        ("ab|cdef", "mallly`aP", "abcd|ecdef"),
        ("|a\nb\nc\nd", "G''", "|a\nb\nc\nd"),
        ("a\n|b\nc\nd", "G``", "a\n|b\nc\nd"),
        ("|a\nb\nc\nd", "Ggg<ctrl+o>", "a\nb\nc\n|d"),
        // A jump from a line that is in the list already takes the place of the one before.
        ("|a\nb\nc\nd", "Ggg<ctrl+o><ctrl+o>", "a\nb\nc\n|d"),
        ("|a\nb\nc\nd", "3GGgg<ctrl+o><ctrl+o>", "a\nb\n|c\nd"),
        ("|a\nb\nc\nd", "3GGgg<ctrl+o><ctrl+o><ctrl+i>", "a\nb\nc\n|d"),
        ("|fn helper() {}\nfn main() {\n    helper();\n}", "/help<cr>n<ctrl+o>", "fn |helper() {}\nfn main() {\n    helper();\n}"),
    ]);
}

#[test]
fn typing() {
    day(&[
        ("|", "ifoo bar<ctrl+w>baz<esc>", "foo ba|z"),
        ("let |x;", "a = 1, y<ctrl+u> = 2<esc>", "let x = |2;"),
        ("|one\ntwo", "yiwjA <ctrl+r>\"<esc>", "one\ntwo on|e"),
        ("|one\ntwo", "\"ayiwjA <ctrl+r>a<esc>", "one\ntwo on|e"),
        ("|let x = 1;", "A<ctrl+o>0// <esc>", "//| let x = 1;"),
        ("|x();", "i<ctrl+t><esc>", "   | x();"),
        ("fn a() {\n    if b {\n        |x();\n    }\n}", "a<ctrl+d><esc>", "fn a() {\n    if b {\n    |x();\n    }\n}"),
        ("|fn a() {\n}", "ox();<esc>", "fn a() {\n    x()|;\n}"),
        ("fn a() {\n    |x();\n}", "oy();<esc>", "fn a() {\n    x();\n    y()|;\n}"),
        ("fn a() {\n    |x();\n}", "Oy();<esc>", "fn a() {\n    y()|;\n    x();\n}"),
        ("fn a() |{}", "a<cr>x();<esc>", "fn a() {\n    x()|;\n}"),
        ("|abc", "ix<esc>", "|xabc"),
        ("|abc", "ax<esc>", "a|xbc"),
        ("  a|bc", "Ix<esc>", "  |xabc"),
        ("a|bc", "Ax<esc>", "abc|x"),
        ("|", "i(<esc>", "|()"),
    ]);
}

#[test]
fn recording_and_playing() {
    day(&[
        ("|id\nname\nemail", "qaIpub <esc>A: String,<esc>jq2@a", "pub id: String,\npub name: String,\npub email: String|,"),
        ("|1\n2\n3", "qa<ctrl+a>jq@a@@", "2\n3\n|4"),
        ("|// TODO a\nx\n// TODO b", "qa/TODO<cr>ciwDONE<esc>q@a", "// DONE a\nx\n// DON|E b"),
        ("|a\nb\nc\nd", "qqA,<esc>jq3@q", "a,\nb,\nc,\nd|,"),
    ]);
}

#[test]
fn numbers() {
    day(&[
        ("let x = |41;", "<ctrl+a>", "let x = 4|2;"),
        ("|width: 10px", "5<ctrl+a>", "width: 1|5px"),
        ("let x = |1;", "3<ctrl+x>", "let x = -|2;"),
        ("|v0.9", "<ctrl+a>", "v|1.9"),
        ("|0x0f", "<ctrl+a>", "0x1|0"),
        ("|a = 1\nb = 1\nc = 1", "<ctrl+a>j.j.", "a = 2\nb = 2\nc = |2"),
    ]);
}

#[test]
fn going_back_and_forth_between_files() {
    let main = "mod util;\n\nfn main() {\n    util::run();\n}\n";
    let util = "pub fn run() {\n    step();\n}\n\nfn step() {}\n";
    let (_dir, root) = folder(&[("main.rs", main), ("util.rs", util)]);
    let mut ed = vim("|");
    ed.run("file.openFolder", json!({"path": root})).run("file.open", json!({"path": root.join("main.rs")}));
    let at = |text: &str, line: usize, col: usize| {
        let start: usize = text.split('\n').take(line).map(|l| l.len() + 1).sum();
        format!("{}|{}", &text[..start + col], &text[start + col..])
    };
    for (keys, file, marked) in [
        ("4G2w", "main.rs", at(main, 3, 10)),
        ("mA:e util.rs<cr>", "util.rs", at(util, 0, 0)),
        ("/step<cr>", "util.rs", at(util, 1, 4)),
        ("n", "util.rs", at(util, 4, 3)),
        ("<ctrl+o>", "util.rs", at(util, 1, 4)),
        ("<ctrl+o>", "util.rs", at(util, 0, 0)),
        ("<ctrl+o>", "main.rs", at(main, 3, 10)),
        ("<ctrl+i>", "util.rs", at(util, 0, 0)),
        ("jmB'A", "main.rs", at(main, 3, 4)),
        ("`B", "util.rs", at(util, 1, 0)),
        ("`A", "main.rs", at(main, 3, 10)),
        ("gt", "util.rs", at(util, 1, 0)),
        ("gT", "main.rs", at(main, 3, 10)),
        (":bn<cr>", "util.rs", at(util, 1, 0)),
        ("`A", "main.rs", at(main, 3, 10)),
        ("gd", "util.rs", at(util, 0, 7)),
        ("<ctrl+o>", "main.rs", at(main, 3, 10)),
        ("<ctrl+i>", "util.rs", at(util, 0, 7)),
    ] {
        ed.vi(keys);
        let front = ed.s.current().unwrap().1.title();
        assert_eq!((front.as_str(), ed.marked()), (file, marked), "{keys}");
    }
    // Changed in one, saved, and taken back from the disk in the other.
    ed.vi("jciwwalk<esc>:w<cr>:bp<cr>xx:e!<cr>");
    let on_disk = std::fs::read_to_string(root.join("util.rs")).unwrap();
    assert_eq!((on_disk.as_str(), ed.text().as_str()), (util.replacen("step();", "walk();", 1).as_str(), main));
}
