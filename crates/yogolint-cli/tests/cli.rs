use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run_command(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_yogolint"))
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = directory.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    directory
}

#[test]
fn check_reports_and_sets_exit_code() {
    let directory = project(&[("src/lib.rs", "struct OrderMgr;\nfn get_value() {}\n")]);
    let output = run_command(directory.path(), &["check"]);
    assert_eq!(output.status.code(), Some(0), "warnings only");
    let text = stdout(&output);
    assert!(text.contains("src/lib.rs:1:13"), "{text}");
    assert!(text.contains("[denied-word]"), "{text}");

    let directory = project(&[("src/lib.rs", "fn load() { let foo = 1; }\n")]);
    let output = run_command(directory.path(), &["check"]);
    assert_eq!(output.status.code(), Some(1), "errors fail");
}

#[test]
fn max_warnings_fails_when_exceeded() {
    let directory = project(&[("src/lib.rs", "struct OrderMgr;\n")]);
    assert_eq!(
        run_command(directory.path(), &["check", "--max-warnings", "0"])
            .status
            .code(),
        Some(1)
    );
    assert_eq!(
        run_command(directory.path(), &["check", "--max-warnings", "1"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn sarif_output() {
    // 英字以外の文字の後でも、列は文字単位で数える
    let directory = project(&[("src/lib.rs", "/* 注文 */ struct OrderMgr;\n")]);
    let output = run_command(directory.path(), &["check", "--format", "sarif"]);
    let report: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["version"], "2.1.0");
    let run = &report["runs"][0];
    assert_eq!(run["tool"]["driver"]["name"], "yogolint");
    let result = &run["results"][0];
    assert_eq!(result["ruleId"], "denied-word");
    let index = result["ruleIndex"].as_u64().unwrap() as usize;
    assert_eq!(run["tool"]["driver"]["rules"][index]["id"], "denied-word");
    let location = &result["locations"][0]["physicalLocation"];
    assert_eq!(location["artifactLocation"]["uri"], "src/lib.rs");
    assert_eq!(location["artifactLocation"]["uriBaseId"], "%SRCROOT%");
    assert_eq!(
        location["region"],
        serde_json::json!({ "startLine": 1, "startColumn": 22, "endColumn": 25 })
    );
    assert_eq!(result["properties"]["identifier"], "OrderMgr");
    // 要約は標準エラーに出し、終了コードは text と同じ
    assert!(String::from_utf8_lossy(&output.stderr).contains("1 ファイル"));
    let text = run_command(directory.path(), &["check"]);
    assert_eq!(output.status.code(), text.status.code());
}

#[test]
fn json_output() {
    let directory = project(&[("src/lib.rs", "fn retrieve_value() {}\n")]);
    let output = run_command(directory.path(), &["check", "--format", "json"]);
    let report: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    let finding = &report["findings"][0];
    assert_eq!(finding["rule"], "avoided-word");
    assert_eq!(finding["suggestions"][0], "get");
    assert_eq!(finding["location"]["line"], 1);
    assert_eq!(report["summary"]["warnings"], 1);
}

#[test]
fn config_include_exclude_and_domain_dictionary() {
    let directory = project(&[
        (
            "yogolint.toml",
            "include = [\"src/**\"]\nexclude = [\"**/generated/**\"]\n",
        ),
        (
            ".yogolint/dicts/domain.toml",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"shukka\"\npos = \"noun\"\ndescription = \"出荷\"\n",
        ),
        ("src/lib.rs", "struct ShukkaDate;\n"),
        ("src/generated/out.rs", "struct Kingaku;\n"),
        ("other/lib.rs", "struct Kingaku;\n"),
    ]);
    let output = run_command(directory.path(), &["check"]);
    assert_eq!(stdout(&output), "", "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn rule_settings_change_severity_and_reject_typos() {
    let directory = project(&[
        ("src/lib.rs", "fn user_delete() {}\n"),
        ("yogolint.toml", "[rules]\nfunction-noun-verb-order = \"error\"\n"),
    ]);
    let output = run_command(directory.path(), &["check"]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(stdout(&output).contains("[function-noun-verb-order]"));

    fs::write(
        directory.path().join("yogolint.toml"),
        "[rules]\nnoun-verb-order = \"none\"\n",
    )
    .unwrap();
    assert_eq!(run_command(directory.path(), &["check"]).status.code(), Some(2));
}

#[test]
fn words_lists_unknown_words_by_count() {
    let directory = project(&[(
        "src/lib.rs",
        "struct KingakuTotal;\nfn load(kingaku: u32, shukka: u32) {}\n",
    )]);
    let output = run_command(directory.path(), &["words", "--format", "json"]);
    let counts: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(counts[0]["word"], "kingaku");
    assert_eq!(counts[0]["count"], 2);
    assert_eq!(counts[1]["word"], "shukka");
}

#[test]
fn context_words_must_be_context_denied_words() {
    let directory = project(&[
        ("src/lib.rs", "fn load(flag: u8) {}\n"),
        ("yogolint.toml", "[rules.denied-word]\ncontext-words = [\"flag\"]\n"),
    ]);
    let output = run_command(directory.path(), &["check"]);
    assert!(stdout(&output).contains("[denied-word]"), "{}", stdout(&output));

    fs::write(
        directory.path().join("yogolint.toml"),
        "[rules.denied-word]\ncontext-words = [\"data\"]\n",
    )
    .unwrap();
    let output = run_command(directory.path(), &["check"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("context-words"));
}

#[test]
fn words_writes_domain_dictionary_draft() {
    let directory = project(&[(
        "src/lib.rs",
        "struct KingakuTotal;\nfn load(kingaku: u32, shukka: u32) {}\n",
    )]);
    let output = run_command(directory.path(), &["words", "--format", "toml"]);
    assert_eq!(output.status.code(), Some(0));
    let draft = stdout(&output);
    // 下書きはそのまま辞書として読める
    let dictionaries = directory.path().join(".yogolint/dicts");
    fs::create_dir_all(&dictionaries).unwrap();
    fs::write(dictionaries.join("domain.toml"), &draft).unwrap();
    let output = run_command(directory.path(), &["check"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert!(!stdout(&output).contains("[unknown-word]"), "{draft}");
}

#[test]
fn dicts_export_writes_read_only_references() {
    let directory = project(&[("src/lib.rs", "struct OrderMgr;\n"), ("yogolint.toml", "")]);
    let references = directory.path().join(".yogolint/dicts/general");
    let export = |current_directory: &Path, args: &[&str]| {
        let output = run_command(current_directory, &[&["dicts", "export"], args].concat());
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        stdout(&output)
    };
    // 下位のディレクトリで実行しても、根に書き出す
    let written_paths = export(&directory.path().join("src"), &["--layer", "verbs,deny"]);
    assert_eq!(
        written_paths,
        "../.yogolint/dicts/general/verbs.toml\n../.yogolint/dicts/general/deny.toml\n"
    );
    let deny = references.join("deny.toml");
    let exported = fs::read_to_string(&deny).unwrap();
    assert!(exported.starts_with("# yogolint ") && exported.contains("参照用"));
    assert!(fs::metadata(&deny).unwrap().permissions().readonly());
    assert!(!references.join("abbrev.toml").exists());

    // 読み取り専用のファイルも置き換える
    export(directory.path(), &[]);
    assert_eq!(fs::read_to_string(&deny).unwrap(), exported);
    assert_eq!(fs::read_dir(&references).unwrap().count(), 6);

    // 書き出したファイルは、壊れていても検査に影響しない
    fs::remove_file(references.join("tech.toml")).unwrap();
    fs::write(references.join("tech.toml"), "broken").unwrap();
    let text = stdout(&run_command(directory.path(), &["check"]));
    assert!(text.contains("[denied-word]"), "{text}");
}

#[test]
fn finds_root_in_parent_directories() {
    let directory = project(&[
        (
            ".yogolint/dicts/domain.toml",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"shukka\"\npos = \"noun\"\n",
        ),
        ("src/order/lib.rs", "struct ShukkaDate;\nstruct OrderMgr;\n"),
    ]);
    // yogolint.toml が無くても、.yogolint/ があれば根とする
    let current_directory = directory.path().join("src/order");
    let text = stdout(&run_command(&current_directory, &["check"]));
    assert!(text.starts_with("../../src/order/lib.rs:2:13"), "{text}");
    assert!(!text.contains("ShukkaDate"), "{text}");
    let text = stdout(&run_command(&current_directory, &["check", "lib.rs"]));
    assert!(text.starts_with("lib.rs:2:13"), "{text}");

    // 根で記録したベースラインは、下位のディレクトリでも効く
    assert!(run_command(directory.path(), &["baseline"]).status.success());
    assert_eq!(stdout(&run_command(&current_directory, &["check"])), "");

    // 近い方の根を使う
    fs::write(current_directory.join("yogolint.toml"), "").unwrap();
    let text = stdout(&run_command(&current_directory, &["check"]));
    assert!(text.contains("ShukkaDate"), "{text}");
}

#[test]
fn old_layout_shows_how_to_move() {
    let fails_with = |files: &[(&str, &str)], expected: &str| {
        let directory = project(files);
        let output = run_command(directory.path(), &["check"]);
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(2), "{error}");
        assert!(error.contains(expected), "{error}");
    };
    fails_with(&[(".yogolint-baseline.json", "{}")], ".yogolint/baseline.json");
    fails_with(
        &[("yogolint.toml", "dictionaries = [\"dicts/domain.toml\"]\n")],
        ".yogolint/dicts/domain.toml",
    );
    fails_with(
        &[(".yogolint/dicts/domain.toml", "version = 1\nlayer = \"deny\"\n")],
        "layer = \"domain\"",
    );
    fails_with(&[(".yogolint/dicts/domain.toml", "")], "空");
}

#[test]
fn baseline_hides_recorded_findings_only() {
    let directory = project(&[(
        "src/lib.rs",
        "struct OrderMgr;\nfn load() { let mgr = 0; }\nfn save() { let mgr = 0; }\n",
    )]);
    let output = run_command(directory.path(), &["baseline"]);
    assert!(output.status.success());
    assert!(directory.path().join(".yogolint/baseline.json").is_file());
    let output = run_command(directory.path(), &["check", "--max-warnings", "0"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert_eq!(stdout(&output), "");

    // 行がずれても外れず、同じ組が記録より多く出れば、多い分を報告する
    fs::write(
        directory.path().join("src/lib.rs"),
        "\n\nstruct OrderMgr;\nfn load() { let mgr = 0; }\nfn save() { let mgr = 0; }\nfn copy() { let mgr = 0; }\nstruct UserMgr;\n",
    )
    .unwrap();
    let output = run_command(directory.path(), &["check", "--format", "json"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let identifiers: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| finding["identifier"].as_str().unwrap())
        .collect();
    assert_eq!(identifiers, ["mgr", "UserMgr"]);
    assert_eq!(report["summary"]["baselined"], 3);
    assert_eq!(report["summary"]["stale_baseline"], 0);

    // 記録した報告が無くなれば、もう無い件数として数える
    fs::write(directory.path().join("src/lib.rs"), "fn load() {}\n").unwrap();
    let output = run_command(directory.path(), &["check", "--format", "json"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["summary"]["stale_baseline"], 3);
}

#[test]
fn baseline_prune_removes_fixed_findings_only() {
    let directory = project(&[
        ("src/lib.rs", "struct OrderMgr;\nstruct UserMgr;\n"),
        ("src/book.rs", "struct BookMgr;\n"),
    ]);
    let prune = || run_command(directory.path(), &["baseline", "--prune"]);
    let error = |output: &std::process::Output| String::from_utf8_lossy(&output.stderr).into_owned();
    // 記録が無ければ、作らずに止まる
    let output = prune();
    assert_eq!(output.status.code(), Some(2));
    assert!(error(&output).contains("--prune を付けずに"), "{}", error(&output));
    let path = directory.path().join(".yogolint/baseline.json");
    assert!(!path.exists());

    assert!(run_command(directory.path(), &["baseline"]).status.success());
    let recorded = fs::read_to_string(&path).unwrap();
    // 直した物が無ければ、同じ内容のまま
    assert!(prune().status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), recorded);

    // 1つ直し、1つ足し、ファイルを1つ消す
    fs::write(
        directory.path().join("src/lib.rs"),
        "struct OrderMgr;\nstruct StockMgr;\n",
    )
    .unwrap();
    fs::remove_file(directory.path().join("src/book.rs")).unwrap();
    let output = prune();
    assert!(output.status.success());
    let message = error(&output);
    assert!(message.contains("2 件を除いた(残り 1 件)"), "{message}");
    assert!(message.contains("記録に無い報告が 1 件"), "{message}");
    let text = stdout(&run_command(directory.path(), &["check"]));
    assert!(text.contains("StockMgr") && !text.contains("OrderMgr"), "{text}");
}

#[test]
fn check_counts_stale_records_of_removed_files() {
    let directory = project(&[
        ("src/order.rs", "struct OrderMgr;\n"),
        ("src/book.rs", "struct BookMgr;\n"),
        ("src/user.rs", "struct UserMgr;\n"),
    ]);
    assert!(run_command(directory.path(), &["baseline"]).status.success());
    let stale_count = |args: &[&str]| {
        let output = run_command(directory.path(), &[&["check", "--format", "json"], args].concat());
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        report["summary"]["stale_baseline"].as_u64().unwrap()
    };
    fs::remove_file(directory.path().join("src/book.rs")).unwrap();
    assert_eq!(stale_count(&[]), 1);
    // 一部だけを検査しても、消えたファイルは数え、検査しなかったファイルは数えない
    fs::write(directory.path().join("src/user.rs"), "struct User;\n").unwrap();
    assert_eq!(stale_count(&["src/order.rs"]), 1);
    assert_eq!(stale_count(&[]), 2);
}

#[test]
fn skips_generated_directories_by_default() {
    let source = "struct OrderMgr;\n";
    let directory = project(&[
        ("Cargo.toml", ""),
        ("src/order.rs", source),
        ("src/target/order.rs", source),
        ("target/debug/order.rs", source),
        ("web/node_modules/order/order.ts", "class OrderMgr {}\n"),
        ("cache/CACHEDIR.TAG", ""),
        ("cache/order.rs", source),
        ("env/pyvenv.cfg", ""),
        ("env/lib/order.py", "class OrderMgr: ...\n"),
        ("java/build.gradle", ""),
        ("java/build/Order.java", "class OrderMgr {}\n"),
    ]);
    let paths = |args: &[&str]| -> Vec<String> {
        let output = run_command(directory.path(), &[&["check"], args].concat());
        let text = stdout(&output);
        text.lines()
            .map(|line| line.split(".rs:").next().unwrap().replace('\\', "/"))
            .collect()
    };
    // `target` という名前でも、隣に Cargo.toml が無ければソースとして検査する
    assert_eq!(paths(&[]), ["src/order", "src/target/order"]);
    // 直に指定すれば検査する
    assert_eq!(paths(&["target"]), ["target/debug/order"]);
}

#[test]
fn domain_dictionary_mistakes_stop_the_check() {
    let directory = project(&[
        ("src/lib.rs", "fn load() {}\n"),
        (
            ".yogolint/dicts/domain.toml",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"shukka\"\npos = \"nuon\"\n",
        ),
    ]);
    let output = run_command(directory.path(), &["check"]);
    assert_eq!(output.status.code(), Some(2));
    let message = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        message.contains("domain.toml") && message.contains("\"nuon\""),
        "{message}"
    );
}

#[test]
fn reports_lines_unread_because_of_conflict_markers() {
    let directory = project(&[(
        "src/order.ts",
        "class OrderPool {}\n\n<<<<<<< HEAD\nclass UserMgr {}\n=======\nclass StockMgr {}\n>>>>>>> topic\n",
    )]);
    let text = stdout(&run_command(directory.path(), &["check"]));
    assert!(
        text.contains("src/order.ts:3:1") && text.contains("[syntax-error]"),
        "{text}"
    );
    assert!(text.contains("3〜7 行目"), "{text}");
}

fn git(directory: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(directory)
        .args(["-c", "user.name=yogolint", "-c", "user.email=yogolint@example.invalid"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[test]
fn diff_reports_changed_lines_only() {
    let directory = project(&[("src/lib.rs", "struct OrderMgr;\nfn load() {}\n")]);
    git(directory.path(), &["init", "-q", "-b", "main"]);
    git(directory.path(), &["add", "."]);
    git(directory.path(), &["commit", "-q", "-m", "first"]);
    git(directory.path(), &["switch", "-q", "-c", "topic"]);
    fs::write(
        directory.path().join("src/lib.rs"),
        "struct OrderMgr;\nfn load() {}\nstruct UserMgr;\n",
    )
    .unwrap();
    fs::write(directory.path().join("src/new.rs"), "struct ItemMgr;\n").unwrap();
    let text = stdout(&run_command(directory.path(), &["check", "--diff", "main"]));
    assert!(text.contains("UserMgr") && text.contains("ItemMgr"), "{text}");
    assert!(!text.contains("OrderMgr"), "{text}");

    let output = run_command(directory.path(), &["check", "--diff", "no-such-branch"]);
    assert_eq!(output.status.code(), Some(2));
}
