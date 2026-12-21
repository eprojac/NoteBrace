use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;

fn request(pattern: &str, root: &Path) -> Request {
    Request {
        pattern: pattern.into(),
        options: Options { case_sensitive: true, ..Options::default() },
        roots: vec![root.into()],
        open_texts: Vec::new(),
        filter: String::new(),
        scan: ScanOptions::default(),
        max_file_size: 1 << 20,
        max_matches: 0,
        older: None,
        marks: None,
    }
}

fn project(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (file, bytes) in files {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    dir
}

fn wait(job: &Job) -> (Vec<FileHits>, Summary) {
    let start = Instant::now();
    let mut files = Vec::new();
    loop {
        for event in job.poll() {
            match event {
                Event::File(hits) => files.push(hits),
                Event::Done(summary) => {
                    files.sort_by(|a: &FileHits, b| a.path.cmp(&b.path));
                    return (files, summary);
                }
            }
        }
        assert!(start.elapsed() < Duration::from_secs(30), "the search does not end");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn search(request: Request) -> (Vec<FileHits>, Summary) {
    wait(&start(request, Arc::new(|| ())).unwrap())
}

fn names(root: &Path, files: &[FileHits]) -> Vec<String> {
    files.iter().map(|f| crate::index::relative(root, &f.path)).collect()
}

/// The hits in a text, without going through a file.
fn hits(pattern: &str, text: &str) -> FileHits {
    let options = Options { regex: true, case_sensitive: true, ..Options::default() };
    super::hits::collect("f".into(), text, &Finder::new(pattern, &options).unwrap().find_all(text), super::hits::MAX_LINE)
}

fn spans(hits: &FileHits) -> Vec<(usize, &str, Vec<&str>)> {
    hits.hits.iter().map(|hit| (hit.line, hit.text.as_str(), hit.spans.iter().map(|s| &hit.text[s.clone()]).collect())).collect()
}

mod searching {
    use super::*;

    #[test]
    fn finds_lines_in_every_readable_file() {
        let dir = project(&[
            ("a.txt", b"one\nneedle and needle\nthree"),
            ("sub/b.txt", b"needle"),
            ("none.txt", b"nothing"),
            ("binary.bin", b"needle\0\0needle"),
            ("latin.txt", b"caf\xE9 needle\r\nx\r\nneedle\r\n"),
            ("wide.txt", b"\xFF\xFEn\0e\0e\0d\0l\0e\0"),
            (".git/objects/x", b"needle"),
        ]);
        let (files, summary) = search(request("needle", dir.path()));
        assert_eq!(names(dir.path(), &files), ["a.txt", "latin.txt", "sub/b.txt", "wide.txt"]);
        assert_eq!(spans(&files[0]), [(1, "needle and needle", vec!["needle", "needle"])]);
        assert_eq!(spans(&files[1]), [(0, "café needle", vec!["needle"]), (2, "needle", vec!["needle"])], "line ends are gone");
        let left_out = LeftOut { not_text: 1, ..LeftOut::default() };
        assert_eq!(summary, Summary { files_searched: 5, files_matched: 4, matches: 6, left_out, ..Summary::default() });
    }

    #[test]
    fn excludes_the_filter_and_the_size_limit_apply() {
        let dir = project(&[("src/a.rs", b"x"), ("src/a.md", b"x"), ("out/a.rs", b"x"), ("src/target/a.rs", b"x"), ("src/big.rs", b"x and more")]);
        let mut request = request("x", dir.path());
        request.filter = "*.rs, -*/target/*".into();
        request.scan.folder_exclude = vec!["out".into()];
        request.max_file_size = 5;
        assert_eq!(names(dir.path(), &search(request).0), ["src/a.rs"]);
    }

    #[test]
    fn what_is_not_searched_is_counted() {
        let dir = project(&[("a.rs", b"x"), ("b.rs", b"x and more"), ("c.rs", b"x\0\0"), ("d.log", b"x"), ("e.txt", b"x"), ("out/f.log", b"x")]);
        let mut request = request("x", dir.path());
        request.scan.folder_exclude = vec!["out".into()];
        request.scan.file_exclude = vec!["*.log".into(), "*.txt".into()];
        request.max_file_size = 5;
        let left_out = |request: &Request| search(request.clone()).1.left_out;
        assert_eq!(left_out(&request), LeftOut { large: 1, not_text: 1, excluded: 2, unreadable: 0 });
        request.filter = "*.log".into();
        assert_eq!(left_out(&request), LeftOut { excluded: 1, ..LeftOut::default() }, "only what was asked for");
        request.roots = vec![dir.path().join("none")];
        assert_eq!(left_out(&request), LeftOut { unreadable: 1, ..LeftOut::default() });
        request.filter = "e.txt".into();
        request.roots = vec![dir.path().join("e.txt")];
        assert_eq!(left_out(&request), LeftOut::default(), "asked for by name");
    }

    #[test]
    fn large_files_are_searched_after_the_others() {
        let large = "needle\n".repeat(2_000_000);
        let dir = project(&[("large.log", large.as_bytes()), ("small.txt", b"needle")]);
        let mut request = request("needle", dir.path());
        (request.max_file_size, request.max_matches) = (20_000_000, 3);
        let (files, summary) = search(request.clone());
        assert_eq!(names(dir.path(), &files), ["large.log", "small.txt"]);
        assert_eq!((summary.files_searched, files[0].hits.len(), files[1].hits.len()), (2, 2, 1));
        request.max_file_size = 10_000_001;
        assert_eq!(search(request).1.left_out.large, 1);
    }

    #[test]
    fn texts_that_do_not_fit_into_memory_together_wait_for_each_other() {
        let (room, done) = (work::Room::default(), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            let all = room.take(u64::MAX / 2);
            for _ in 0..2 {
                scope.spawn(|| {
                    let _place = room.take(1);
                    done.fetch_add(1, Ordering::SeqCst);
                });
            }
            std::thread::sleep(Duration::from_millis(50));
            assert_eq!(done.load(Ordering::SeqCst), 0);
            drop(all);
        });
        assert_eq!(done.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_place_outside_the_project_can_be_searched() {
        let (dir, other) = (project(&[("a", b"x")]), project(&[("b/c", b"x"), ("d", b"x")]));
        let mut request = request("x", dir.path());
        request.filter = other.path().join("b").to_string_lossy().into_owned();
        assert_eq!(names(other.path(), &search(request).0), ["b/c"]);
    }

    #[test]
    fn unsaved_text_is_searched_instead_of_the_file() {
        let dir = project(&[("a.rs", b"old"), ("skip/b.rs", b"old"), ("c.rs", b"old")]);
        let mut request = request("old|new", dir.path());
        request.options.regex = true;
        request.scan.folder_exclude = vec!["skip".into()];
        let open = |name: &str, text: &str| (dir.path().join(name), Arc::<str>::from(text));
        request.open_texts = vec![
            open("a.rs", "a new text\nnew"),
            open("skip/b.rs", "new"),
            open("fresh.rs", "new"),
            open("skip/fresh.rs", "new"),
            ("/elsewhere/x.rs".into(), "new".into()),
        ];
        let (files, summary) = search(request);
        assert_eq!(names(dir.path(), &files), ["a.rs", "c.rs", "fresh.rs"]);
        assert_eq!(files[0].hits.len(), 2);
        assert_eq!(summary.files_searched, 3);
    }

    #[test]
    fn without_folders_the_open_texts_are_searched() {
        let mut request = request("x", Path::new("/"));
        request.roots.clear();
        request.open_texts = vec![("untitled".into(), "x".into()), ("other".into(), "y".into())];
        let (files, summary) = search(request);
        assert_eq!((files.len(), summary.files_searched), (1, 2));
    }

    #[test]
    fn a_file_in_two_project_folders_is_searched_once() {
        let dir = project(&[("a/x", b"needle"), ("y", b"needle")]);
        let mut request = request("needle", dir.path());
        request.roots.push(dir.path().join("a"));
        assert_eq!(search(request).1, Summary { files_searched: 2, files_matched: 2, matches: 2, ..Summary::default() });
    }

    /// Otherwise "replace in files" would replace in it twice.
    #[cfg(unix)]
    #[test]
    fn a_file_with_links_to_it_is_searched_once_and_under_its_own_name() {
        use std::os::unix::fs::symlink;
        let (dir, other) = (project(&[("m/a.rs", b"needle")]), project(&[("out.rs", b"needle")]));
        for (name, target) in [("link.rs", "m/a.rs"), ("z.rs", "link.rs"), ("broken.rs", "nowhere"), ("self.rs", "self.rs")] {
            symlink(dir.path().join(target), dir.path().join(name)).unwrap();
        }
        symlink(other.path().join("out.rs"), dir.path().join("out1.rs")).unwrap();
        symlink(other.path().join("out.rs"), dir.path().join("out2.rs")).unwrap();
        symlink(dir.path(), dir.path().join("m/loop")).unwrap();
        let (files, summary) = search(request("needle", dir.path()));
        assert_eq!(names(dir.path(), &files), ["m/a.rs", "out1.rs"]);
        assert_eq!((summary.files_searched, summary.matches), (2, 2));
        let only_link = Request { filter: "link.rs".into(), ..request("needle", dir.path()) };
        assert_eq!(names(dir.path(), &search(only_link).0), ["link.rs"], "the file itself is not asked for");
    }

    #[cfg(unix)]
    #[test]
    fn unsaved_text_is_found_by_any_name_of_its_folder() {
        let dir = project(&[("real/a.rs", b"old")]);
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("alias")).unwrap();
        for (root, open) in [("real", "alias"), ("alias", "real")] {
            let mut request = request("old|new", &dir.path().join(root));
            request.options.regex = true;
            let text = |name: &str| (dir.path().join(open).join(name), Arc::<str>::from("new"));
            request.open_texts = vec![text("a.rs"), text("fresh.rs")];
            request.roots.push(dir.path().join(open));
            let (files, _) = search(request);
            assert_eq!(names(&dir.path().join(open), &files), ["a.rs", "fresh.rs"]);
            assert!(files.iter().all(|file| file.hits[0].text == "new"));
        }
    }

    #[test]
    fn a_single_file_can_be_the_place_to_search() {
        let dir = project(&[("a.log", b"old"), ("b.log", b"old")]);
        let mut request = request("old|new", &dir.path().join("a.log"));
        request.options.regex = true;
        request.scan.file_exclude = vec!["*.log".into()];
        assert_eq!(names(dir.path(), &search(request.clone()).0), ["a.log"], "asked for by name");
        request.roots = vec![dir.path().join("fresh.log")];
        request.open_texts = vec![(dir.path().join("fresh.log"), "new".into())];
        assert_eq!(names(dir.path(), &search(request.clone()).0), ["fresh.log"], "not saved yet");
        request.filter = "*.log".into();
        assert_eq!(search(request).0.len(), 1);
    }

    #[test]
    fn stops_at_the_limit_and_says_so() {
        let files: Vec<(String, Vec<u8>)> = (0..50).map(|i| (format!("f{i}"), b"x x x\nx\n".to_vec())).collect();
        let dir = project(&files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect::<Vec<_>>());
        let mut request = request("x", dir.path());
        request.max_matches = 10;
        let (found, summary) = search(request.clone());
        let spans: usize = found.iter().flat_map(|f| &f.hits).map(|h| h.spans.len()).sum();
        assert_eq!((spans, summary.matches, summary.truncated, summary.files_matched), (10, 10, true, found.len()));
        request.max_matches = 200;
        let (_, summary) = search(request);
        assert_eq!((summary.matches, summary.truncated), (200, false), "exactly as many as allowed");
    }

    #[test]
    fn a_bad_or_empty_pattern_is_refused() {
        let mut request = request("a(", Path::new("/"));
        request.options.regex = true;
        assert!(start(request.clone(), Arc::new(|| ())).err().unwrap().contains(") is missing"));
        request.pattern.clear();
        assert!(start(request, Arc::new(|| ())).is_err());
    }

    #[test]
    fn a_search_without_a_thread_says_so() {
        // No computer has room for a stack of this size.
        let thread = std::thread::Builder::new().stack_size(1 << 60);
        let error = work::start_on(thread, request("a", Path::new("/")), Arc::new(|| ())).err();
        assert!(error.is_some_and(|error| error.starts_with("The search cannot start: ")));
    }

    #[test]
    fn every_event_wakes_and_done_comes_last() {
        let dir = project(&[("a", b"x"), ("b", b"x"), ("c", b"")]);
        let count = Arc::new(AtomicUsize::new(0));
        let woken = count.clone();
        let job = start(request("x", dir.path()), Arc::new(move || _ = woken.fetch_add(1, Ordering::SeqCst))).unwrap();
        let begin = Instant::now();
        while count.load(Ordering::SeqCst) < 3 {
            assert!(begin.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
        let events = job.poll();
        assert_eq!(events.len(), 3);
        assert!(matches!(events[2], Event::Done(_)));
        assert_eq!(job.searched(), 3);
        assert!(job.poll().is_empty());
    }

    #[test]
    fn a_search_can_be_cancelled_in_the_middle_of_a_file() {
        let dir = project(&[("a", "a".repeat(100_000).as_bytes())]);
        let mut request = request(r"(a+)+\1$b", dir.path());
        request.options.regex = true;
        let job = start(request, Arc::new(|| ())).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let begin = Instant::now();
        job.cancel();
        let (files, summary) = wait(&job);
        assert!(files.is_empty() && summary.cancelled, "{summary:?}");
        assert!(begin.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn files_that_vanish_and_searches_nobody_waits_for_do_no_harm() {
        let files: Vec<String> = (0..2_000).map(|i| format!("d{}/f{i}", i % 50)).collect();
        let dir = project(&files.iter().map(|name| (name.as_str(), b"needle\n".as_slice())).collect::<Vec<_>>());
        let searching = || start(request("needle", dir.path()), Arc::new(|| ())).unwrap();
        let jobs: Vec<Job> = (0..10).map(|_| searching()).collect();
        let job = searching();
        drop(jobs);
        for name in files.iter().step_by(2) {
            fs::remove_file(dir.path().join(name)).unwrap();
        }
        let (found, summary) = wait(&job);
        assert_eq!((summary.files_searched, summary.matches), (found.len(), found.len()));
        assert!((1_000..=2_000).contains(&found.len()) && !summary.cancelled, "{summary:?}");
        job.cancel();
        assert!(job.poll().is_empty(), "nothing comes after the end");
    }

    #[test]
    fn what_the_editor_shows_is_found_whatever_the_encoding() {
        let russian = "\u{421}\u{44a}\u{435}\u{448}\u{44c} \u{435}\u{449}\u{451} \u{44d}\u{442}\u{438}\u{445} \u{43c}\u{44f}\u{433}\u{43a}\u{438}\u{445} \u{444}\u{440}\u{430}\u{43d}\u{446}\u{443}\u{437}\u{441}\u{43a}\u{438}\u{445} \u{431}\u{443}\u{43b}\u{43e}\u{43a}, \u{434}\u{430} \u{432}\u{44b}\u{43f}\u{435}\u{439} \u{447}\u{430}\u{44e}.\n";
        let bytes = |name: &str| encoding_rs::Encoding::for_label(name.as_bytes()).unwrap().encode(russian).0.into_owned();
        let wide: Vec<u8> = russian.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let dir = project(&[("cp1251", &bytes("windows-1251")), ("koi8", &bytes("koi8-u")), ("wide", &wide)]);
        let (files, _) = search(request("\u{431}\u{443}\u{43b}\u{43e}\u{43a}", dir.path()));
        assert_eq!(names(dir.path(), &files), ["cp1251", "koi8", "wide"]);
        assert!(
            files.iter().all(|file| file.hits[0].column() == russian.find("\u{431}\u{443}\u{43b}\u{43e}\u{43a}").unwrap()),
            "the column is the one in the editor"
        );
    }

    #[test]
    fn a_pattern_too_slow_for_one_file_does_not_hide_the_others() {
        let slow = "a".repeat(5_000);
        let dir = project(&[("a", slow.as_bytes()), ("b", b"aab")]);
        let mut request = request(r"(a+)+\1$b|aab", dir.path());
        request.options.regex = true;
        let again = request.clone();
        let (files, summary) = search(request);
        assert_eq!((names(dir.path(), &files), summary.files_searched), (vec!["b".to_string()], 2));
        let problem = summary.problem.unwrap();
        assert!(problem.contains("a: The pattern takes too long") && problem.ends_with("repeats."), "{problem}");
        let dir = project(&[("a", slow.as_bytes()), ("b", slow.as_bytes()), ("c", slow.as_bytes())]);
        let problem = search(Request { roots: vec![dir.path().into()], ..again }).1.problem.unwrap();
        assert!(problem.ends_with("The same goes for 2 more files."), "{problem}");
    }

    #[test]
    fn many_files_are_searched_quickly() {
        let text = "fn needle() {}\nlet x = 1;\n".repeat(200);
        let files: Vec<String> = (0..1_000).map(|i| format!("d{}/f{i}.rs", i % 20)).collect();
        let dir = project(&files.iter().map(|name| (name.as_str(), text.as_bytes())).collect::<Vec<_>>());
        let begin = Instant::now();
        let (_, summary) = search(request("needle", dir.path()));
        assert_eq!((summary.files_searched, summary.matches), (1_000, 200_000));
        assert!(begin.elapsed() < Duration::from_secs(30), "{:?}", begin.elapsed());
    }
}

mod lines {
    use super::*;

    #[test]
    fn matches_in_one_line_share_a_hit() {
        assert_eq!(spans(&hits("é", "aéé\nb\né")), [(0, "aéé", vec!["é", "é"]), (2, "é", vec!["é"])]);
        assert_eq!(spans(&hits("^", "a\n\nb")), [(0, "a", vec![""]), (1, "", vec![""]), (2, "b", vec![""])]);
        assert!(hits("x", "").hits.is_empty());
    }

    #[test]
    fn a_match_over_lines_marks_each_of_them() {
        assert_eq!(spans(&hits(r"b\n\nc", "ab\n\ncd")), [(0, "ab", vec!["b"]), (1, "", vec![""]), (2, "cd", vec!["c"])]);
        assert_eq!(spans(&hits(r"b\n", "ab\ncd")), [(0, "ab", vec!["b"])], "the line after the break has no part in it");
        assert_eq!(spans(&hits(r"b\nc", "ab\nc b\nc")), [(0, "ab", vec!["b"]), (1, "c b", vec!["c", "b"]), (2, "c", vec!["c"])]);
        assert_eq!(hits(r"[\s\S]+", &"x\n".repeat(100)).hits.len(), 20);
    }

    #[test]
    fn context_lines_are_collected_once_and_never_for_a_hit() {
        let text: String = (0..30).map(|i| if [0, 8, 20].contains(&i) { format!("hit {i}\n") } else { format!("line {i}\n") }).collect();
        let found = hits("hit", &text);
        assert_eq!(found.before.keys().copied().collect::<Vec<_>>(), [6, 7, 18, 19]);
        assert_eq!(found.after.keys().copied().collect::<Vec<_>>(), [1, 2, 9, 10, 21, 22]);
        assert_eq!(found.before[&7], "line 7");
        let close = hits("hit", "a\nhit\nhit\nb\n");
        assert_eq!((close.before.len(), close.after.len()), (1, 1), "the end of the text is no line");
    }

    #[test]
    fn long_lines_are_cut_shorter_when_there_are_very_many() {
        let dir = project(&[("a", format!("{0} needle {0}\n", "x".repeat(2_000)).repeat(8_000).as_bytes())]);
        let request = Request { max_file_size: 0, ..request("needle", dir.path()) };
        let (files, _) = search(request.clone());
        let length: usize = files[0].hits.iter().map(|hit| hit.text.len()).sum();
        assert!((200 * 8_000..900 * 8_000).contains(&length), "{length}");
        assert!(files[0].hits.iter().all(|hit| &hit.text[hit.spans[0].clone()] == "needle"));
    }

    #[test]
    fn a_very_long_line_is_cut_around_its_matches() {
        let text = format!("{}needle{}needle", "é".repeat(5_000), "x".repeat(5_000));
        let found = hits("needle", &text);
        assert_eq!(found.hits.len(), 2);
        for hit in &found.hits {
            assert!(hit.text.len() < 1_004 && hit.offset > 0, "{}", hit.offset);
            assert_eq!(&hit.text[hit.spans[0].clone()], "needle");
            assert_eq!(&text[hit.column()..hit.column() + 6], "needle");
        }
        assert!(found.hits[0].cut && !found.hits[1].cut);
        let one = hits("é+", &text);
        assert_eq!((one.hits.len(), one.hits[0].offset, one.hits[0].spans[0].clone()), (1, 0, 0..1_000), "a long match is cut too");
    }

    #[test]
    fn a_huge_line_full_of_matches_is_handled_quickly() {
        let begin = Instant::now();
        let found = hits("ab", &"ab ".repeat(400_000));
        assert_eq!(found.hits.iter().map(|hit| hit.spans.len()).sum::<usize>(), 400_000);
        assert!(begin.elapsed() < Duration::from_secs(30), "{:?}", begin.elapsed());
    }
}

mod results_text {
    use super::*;

    fn formatted(files: &[(&str, &str)], pattern: &str, context: usize) -> Formatted {
        let mut request = request(pattern, Path::new("/"));
        request.options.regex = true;
        let files: Vec<FileHits> = files.iter().map(|(name, text)| FileHits { path: name.into(), ..hits(pattern, text) }).collect();
        let matches = files.iter().flat_map(|f| &f.hits).map(|h| h.spans.len()).sum();
        let summary = Summary { files_searched: 214, files_matched: files.len(), matches, ..Summary::default() };
        format(&request, &files, Some(&summary), context)
    }

    #[test]
    fn looks_like_this() {
        let text = "one\nneedle é needle\nthree\nfour\nfive\nsix\nneedle";
        let out = formatted(&[("/p/b.rs", "needle\n"), ("/p/a.rs", text)], "needle", 1);
        assert_eq!(
            out.text,
            "\"needle\": 4 matches in 2 of 214 files (regular expression, match case)\n\
             \n\
             /p/a.rs  (3)\n\
             \x20   1 | one\n\
             \x20   2 > needle é needle\n\
             \x20   3 | three\n\
             \x20     ⋯\n\
             \x20   6 | six\n\
             \x20   7 > needle\n\
             \n\
             /p/b.rs  (1)\n\
             \x20   1 > needle\n"
        );
    }

    #[test]
    fn every_line_has_its_jump() {
        let out = formatted(&[("/p/a.rs", "one\n  needle é needle\nthree\n")], "needle", 1);
        assert_eq!(out.jumps.len(), out.text.split('\n').count());
        let jump = |line, column| Some(Jump { path: "/p/a.rs".into(), line, column });
        assert_eq!(out.jumps, [None, None, jump(1, 2), jump(0, 0), jump(1, 2), jump(2, 0), None]);
    }

    #[test]
    fn the_spans_point_at_the_matches() {
        let long = "é".repeat(3_000) + "needle";
        let out = formatted(&[("/é/b", &long), ("/é/a", "é needle\nneedleneedle")], "needle", 2);
        assert_eq!(out.match_spans.len(), 4);
        assert!(out.match_spans.iter().all(|span| &out.text[span.clone()] == "needle"));
        assert!(out.match_spans.is_sorted_by_key(|span| span.start));
        assert!(out.text.contains(" > …é"));
    }

    #[test]
    fn marks_of_a_file_are_told_again_in_the_lines_that_show() {
        let long = format!("{} needle ab{}", "x".repeat(3_000), "y".repeat(3_000));
        let dir = project(&[("a.txt", b"ab\n1 ab cd\nneedle ab ab\n2 ab\n\n\n\n\n\n\n\n\n\n\nab\n"), ("b.txt", long.as_bytes()), ("c.txt", b"no")]);
        // A mark is each `ab`, and what stands from `cd` to the next line's end.
        let marks = |_: &Path, text: &str| {
            let mut found: Vec<_> = text.match_indices("ab").map(|(i, m)| i..i + m.len()).collect();
            found.extend(text.find("cd").map(|i| i..i + 9));
            found.sort_by_key(|r| r.start);
            found
        };
        let request = Request { marks: Some(Marks(Arc::new(marks))), ..request("needle", dir.path()) };
        let (files, summary) = search(request.clone());
        let out = format(&request, &files, Some(&summary), 1);
        let told: Vec<&str> = out.marks.iter().map(|m| &out.text[m.clone()]).collect();
        assert_eq!(told, ["ab", "cd", "needle", "ab", "ab", "ab", "ab"], "{}", out.text);
    }

    #[test]
    fn neighbouring_groups_are_not_separated() {
        let out = formatted(&[("a", "needle\nb\nc\nneedle\nd\n")], "needle", 1);
        assert!(!out.text.contains('⋯'), "{}", out.text);
        let out = formatted(&[("a", "needle\nb\nneedle\n")], "needle", 0);
        assert!(out.text.contains("    1 > needle\n      ⋯\n    3 > needle\n"), "{}", out.text);
    }

    #[test]
    fn large_line_numbers_stay_aligned() {
        let text = "x\n".repeat(123_455) + "needle\ny\n";
        let out = formatted(&[("a", &text)], "needle", 1);
        assert!(out.text.contains("\n123455 | x\n123456 > needle\n123457 | y\n"), "{}", out.text);
    }

    #[test]
    fn a_running_search_has_no_totals() {
        let out = format(&request("a\nb", Path::new("/")), &[], None, 2);
        assert_eq!((out.text.as_str(), out.jumps.len()), ("\"a\\nb\": looking… (match case)\n", 2));
        let out = format(&request(&"é\n".repeat(50_000), Path::new("/")), &[], None, 2);
        assert_eq!(out.text, format!("\"{}…\": looking… (match case)\n", "é\\n".repeat(100)), "a long pattern is shortened");
    }

    #[test]
    fn the_first_line_tells_how_it_ended() {
        let mut request = request("x", Path::new("/"));
        request.options = Options { whole_word: true, ..Options::default() };
        request.filter = " src/, *.rs ".into();
        let end = |summary: Summary| format(&request, &[], Some(&summary), 2).text;
        assert_eq!(end(Summary { files_searched: 1, ..Summary::default() }), "\"x\" in src/, *.rs: nothing in 1 file (whole words)\n");
        assert_eq!(
            end(Summary { matches: 1, files_matched: 1, files_searched: 3, truncated: true, ..Summary::default() }),
            "\"x\" in src/, *.rs: 1 match in 1 of 3 files (whole words), and more that are not shown\n"
        );
        let text = end(Summary { cancelled: true, problem: Some("a: too\nslow".into()), ..Summary::default() });
        assert!(text.ends_with(", stopped early\na: too\\nslow\n"), "{text}");
        let left_out = |large, not_text, unreadable, excluded| {
            let text = end(Summary { left_out: LeftOut { large, not_text, unreadable, excluded }, ..Summary::default() });
            text.lines().nth(1).map(str::to_owned)
        };
        assert_eq!(left_out(0, 0, 0, 0), None);
        assert_eq!(left_out(1, 1, 0, 0).unwrap(), "Not searched: 1 file above 1 MB, 1 file that is not text");
        assert_eq!(
            left_out(0, 3, 2, 4).unwrap(),
            "Not searched: 3 files that are not text, 2 files or folders that cannot be opened, \
             4 files left out by Settings > Project and Search"
        );
        request.options = Options::default();
        request.filter.clear();
        let text = format(&request, &[], Some(&Summary { files_searched: 2, ..Summary::default() }), 2).text;
        assert_eq!(text, "\"x\": nothing in 2 files\n", "no options, no brackets");
    }
}

#[test]
fn replaces_in_a_text() {
    let mut request = request(r"(\w+)=(\w+)", Path::new("/"));
    assert_eq!(replace_in_text("a=b", &request, "x"), Ok(("a=b".into(), 0)), "not a regular expression yet");
    request.options.regex = true;
    assert_eq!(replace_in_text("a=b\nc=d", &request, "$2=$1"), Ok(("b=a\nd=c".into(), 2)));
    request.pattern = "(".into();
    assert!(replace_in_text("a", &request, "").is_err());
}

/// Random texts and patterns: everything in the results has to lead back to the matches.
mod there_and_back {
    use super::*;
    use std::collections::BTreeSet;

    fn roll(dice: &mut u64, sides: usize) -> usize {
        *dice = dice.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*dice >> 33) as usize % sides
    }

    /// The part of each match in each line, as offsets in the text.
    fn pieces(text: &str, matches: &[Range<usize>]) -> BTreeSet<(usize, usize)> {
        let mut out = BTreeSet::new();
        for found in matches {
            let mut start = found.start;
            for line in text[found.clone()].split('\n').take(20) {
                // What comes after the last line break of a match is only a part when there is something.
                if start == found.start || !line.is_empty() || start < found.end {
                    out.insert((start, start + line.len()));
                }
                start += line.len() + 1;
            }
        }
        out
    }

    #[test]
    fn every_jump_and_every_span_leads_to_the_match() {
        let mut dice = 4;
        let patterns = ["ab", "é+", "^", "$", r"b\n+a?", "[ab]{3}", r"\S+ab\S+", r"(?s)a.{1,40}b", "a(?=b)", r"\n", r"ab[^\n]*", "漢|ab"];
        for round in 0..1_500 {
            let request = Request {
                options: Options { regex: true, case_sensitive: true, ..Options::default() },
                ..request(patterns[round % patterns.len()], Path::new("/"))
            };
            let finder = Finder::new(&request.pattern, &request.options).unwrap();
            let texts: Vec<String> = (0..1 + roll(&mut dice, 3))
                .map(|_| {
                    // Sometimes lines that are too long to be shown whole.
                    let (length, breaks) = if roll(&mut dice, 4) == 0 { (4_000, 700) } else { (60, 4) };
                    let letters = ["a", "b", "ab", "é", "漢", " ", "x"];
                    (0..roll(&mut dice, length)).map(|_| if roll(&mut dice, breaks) == 0 { "\n" } else { letters[roll(&mut dice, 7)] }).collect()
                })
                .collect();
            let names: Vec<PathBuf> = (0..texts.len()).rev().map(|i| format!("/p/{i}.txt").into()).collect();
            let files: Vec<FileHits> = names
                .iter()
                .zip(&texts)
                .map(|(name, text)| super::hits::collect(name.clone(), text, &finder.find_all(text), super::hits::MAX_LINE))
                .collect();
            let out = format(&request, &files, (round % 2 == 0).then(Summary::default).as_ref(), round % 7);

            assert_eq!(out.jumps.len(), out.text.split('\n').count());
            assert!(out.match_spans.is_sorted_by(|a, b| a.end <= b.start));
            let mut seen: Vec<BTreeSet<(usize, usize)>> = vec![BTreeSet::new(); texts.len()];
            let mut spans = out.match_spans.iter().peekable();
            let mut start = 0;
            for (line, jump) in out.text.split('\n').zip(&out.jumps) {
                let end = start + line.len();
                let Some(jump) = jump else {
                    assert!(spans.peek().is_none_or(|span| span.start >= end), "a span in {line:?}");
                    start = end + 1;
                    continue;
                };
                let file = names.iter().position(|name| *name == jump.path).unwrap();
                let source = texts[file].split('\n').nth(jump.line).unwrap();
                let source_start: usize = texts[file].split('\n').take(jump.line).map(|line| line.len() + 1).sum();
                assert!(source.is_char_boundary(jump.column), "{jump:?}");
                let mut first = None;
                while let Some(span) = spans.next_if(|span| span.start <= end) {
                    assert!(span.end <= end);
                    let place = source_start + jump.column + span.start - *first.get_or_insert(span.start);
                    assert_eq!(out.text[span.clone()], texts[file][place..place + span.len()], "{} {line:?}", request.pattern);
                    seen[file].insert((place, place + span.len()));
                }
                if line.starts_with('/') {
                    assert!(line.starts_with(&format!("{}  (", jump.path.display())) && line.ends_with(')'), "{line:?}");
                } else {
                    let (number, rest) = line.trim_start().split_at((jump.line + 1).to_string().len());
                    assert_eq!(number, (jump.line + 1).to_string());
                    assert_eq!(rest.starts_with(" > "), first.is_some(), "{line:?}");
                    assert!(source.contains(rest[3..].trim_matches('…')), "{line:?}");
                }
                start = end + 1;
            }
            for (file, text) in texts.iter().enumerate() {
                let wanted = pieces(text, &finder.find_all(text));
                if text.split('\n').all(|line| line.len() <= 900) {
                    assert_eq!(seen[file], wanted, "{} in {text:?}", request.pattern);
                } else {
                    // Only a match that does not fit into what is shown of a long line is cut.
                    let short = |list: &BTreeSet<(usize, usize)>| list.iter().map(|(a, b)| (*a, (b - a).min(890))).collect::<Vec<_>>();
                    assert_eq!(short(&seen[file]), short(&wanted), "{} in a long line", request.pattern);
                }
            }
        }
    }
}
