//! `--diff <ref>`: 指定した参照から変えた行の報告だけを残す。
//!
//! 比べる相手は、参照と HEAD の分岐点(merge-base)。参照の側で後から入った変更は数えない。
//! 作業ツリーのまだコミットしていない変更と、git が追跡していない新しいファイルも、変えたものとみなす。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::output::FileFinding;

/// ファイル(絶対パス)ごとの、変えた行の範囲(1 始まり、両端を含む)。None はファイル全体
pub struct ChangedLines {
    files: HashMap<PathBuf, Option<Vec<(usize, usize)>>>,
}

fn git(directory: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(directory)
        .args(args)
        .output()
        .context("git を実行できない")?;
    if !output.status.success() {
        bail!(
            "git {} が失敗した: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

impl ChangedLines {
    /// カレントディレクトリのリポジトリで、`reference` から変えた行を集める
    pub fn collect(reference: &str) -> Result<ChangedLines> {
        let top =
            git(Path::new("."), &["rev-parse", "--show-toplevel"]).context("--diff は git のリポジトリの中で使う")?;
        let top = PathBuf::from(top.trim());
        let top = top.canonicalize().unwrap_or(top);
        let branch_point = git(&top, &["merge-base", reference, "HEAD"])
            .with_context(|| format!("--diff の参照 {reference} と HEAD の分岐点が見つからない"))?;
        let diff = git(
            &top,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "--unified=0",
                "--no-color",
                "--no-ext-diff",
                branch_point.trim(),
            ],
        )?;
        let mut changed = ChangedLines::parse(&top, &diff);
        let new_files = git(
            &top,
            &["ls-files", "--others", "--exclude-standard", "--full-name", "-z"],
        )?;
        for path in new_files.split('\0').filter(|path| !path.is_empty()) {
            changed.files.insert(top.join(path), None);
        }
        Ok(changed)
    }

    /// `git diff --unified=0` の出力から、新しい側の行の範囲を取り出す
    fn parse(top: &Path, diff: &str) -> ChangedLines {
        let mut files: HashMap<PathBuf, Option<Vec<(usize, usize)>>> = HashMap::new();
        let mut current_path: Option<PathBuf> = None;
        let mut previous_line = "";
        for line in diff.lines() {
            // ファイル名の行は「--- 」の次の「+++ 」。追加した行の中身が「++」で始まるときと区別する
            let header = previous_line.starts_with("--- ");
            previous_line = line;
            if let Some(path) = line.strip_prefix("+++ ").filter(|_| header) {
                // 削除したファイルは /dev/null
                current_path = path.strip_prefix("b/").map(|path| top.join(path));
                if let Some(path) = &current_path {
                    files.entry(path.clone()).or_insert_with(|| Some(Vec::new()));
                }
            } else if let (Some(path), Some(hunk)) = (&current_path, line.strip_prefix("@@ ")) {
                // @@ -12,3 +14,5 @@ → 14 行目から 5 行。件数を省けば 1 行、0 なら削除だけ
                let Some(new) = hunk.split(' ').find_map(|part| part.strip_prefix('+')) else {
                    continue;
                };
                let mut numbers = new.splitn(2, ',').map(|number| number.parse::<usize>().ok());
                let (Some(Some(start)), count) = (numbers.next(), numbers.next()) else {
                    continue;
                };
                let count = count.flatten().unwrap_or(1);
                if count == 0 {
                    continue;
                }
                if let Some(Some(ranges)) = files.get_mut(path) {
                    ranges.push((start, start + count - 1));
                }
            }
        }
        ChangedLines { files }
    }

    fn contains(&self, path: &Path, line: usize) -> bool {
        let Ok(absolute) = path.canonicalize() else {
            return false;
        };
        match self.files.get(&absolute) {
            Some(None) => true,
            Some(Some(ranges)) => ranges.iter().any(|&(start, end)| (start..=end).contains(&line)),
            None => false,
        }
    }

    /// 変えた行にある報告だけを残す
    pub fn filter(&self, findings: Vec<FileFinding>) -> Vec<FileFinding> {
        findings
            .into_iter()
            .filter(|file_finding| self.contains(&file_finding.path, file_finding.finding.location.line))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_new_side_ranges() {
        let diff = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,0 +2,3 @@
+x
@@ -10 +13 @@
-y
+z
@@ -20,2 +22,0 @@
-w
diff --git a/src/gone.rs b/src/gone.rs
--- a/src/gone.rs
+++ /dev/null
@@ -1 +0,0 @@
-v
";
        let top = Path::new("/repo");
        let changed = ChangedLines::parse(top, diff);
        assert_eq!(changed.files[&top.join("src/a.rs")], Some(vec![(2, 4), (13, 13)]));
        assert_eq!(changed.files.len(), 1);
    }
}
