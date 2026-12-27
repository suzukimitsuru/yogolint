//! baseline: 今ある違反を記録し、以後は新しい違反だけを報告する。
//!
//! 報告は行番号ではなく「ファイル・識別子・規則・語」の組で記録する。編集で行がずれても外れない。
//! 同じファイルに同じ組が何度も出る(関数ごとの同名の変数など)ので、組ごとに件数を持つ。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use yogolint_core::Rule;

use crate::output::{FileFinding, display_path};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
pub struct Baseline {
    version: u32,
    findings: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    /// 設定ファイルのあるディレクトリからの相対パス(区切りは `/`)
    path: String,
    identifier: String,
    rule: Rule,
    word: String,
    count: usize,
}

/// 照合の鍵: (パス, 識別子, 規則名, 語)
type Key = (String, String, &'static str, String);

/// 設定ファイルのあるディレクトリからの相対パスを求める。どこから実行しても同じ鍵になるようにする。
/// 実際のパスの問い合わせは遅いので、同じファイルなら1回で済ませる
struct RelativePaths {
    root: Option<PathBuf>,
    known_paths: HashMap<PathBuf, String>,
}

impl RelativePaths {
    fn new(root: &Path) -> RelativePaths {
        RelativePaths {
            root: root.canonicalize().ok(),
            known_paths: HashMap::new(),
        }
    }

    fn get(&mut self, path: &Path) -> String {
        if let Some(relative) = self.known_paths.get(path) {
            return relative.clone();
        }
        let absolute_path = path.canonicalize().ok();
        let relative = match (&self.root, &absolute_path) {
            (Some(base), Some(absolute)) => absolute.strip_prefix(base).unwrap_or(path),
            _ => path,
        };
        let relative = display_path(relative);
        self.known_paths.insert(path.to_path_buf(), relative.clone());
        relative
    }

    fn key(&mut self, file_finding: &FileFinding) -> Key {
        (
            self.get(&file_finding.path),
            file_finding.finding.identifier.clone(),
            file_finding.finding.rule.as_str(),
            file_finding.finding.word.clone(),
        )
    }
}

impl Baseline {
    /// 報告から作る。同じ内容なら同じファイルになるよう、鍵の順に並べる
    pub fn from_findings(root: &Path, findings: &[FileFinding]) -> Baseline {
        let mut paths = RelativePaths::new(root);
        let mut counts: BTreeMap<Key, (Rule, usize)> = BTreeMap::new();
        for file_finding in findings {
            counts
                .entry(paths.key(file_finding))
                .or_insert((file_finding.finding.rule, 0))
                .1 += 1;
        }
        let findings = counts
            .into_iter()
            .map(|((path, identifier, _, word), (rule, count))| Entry {
                path,
                identifier,
                rule,
                word,
                count,
            })
            .collect();
        Baseline {
            version: VERSION,
            findings,
        }
    }

    /// ファイルが無ければ None
    pub fn read(path: &Path) -> Result<Option<Baseline>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("ベースライン {} を読めない", path.display())),
        };
        let baseline: Baseline =
            serde_json::from_str(&text).with_context(|| format!("ベースライン {} が不正", path.display()))?;
        if baseline.version != VERSION {
            bail!(
                "ベースライン {} の版 {} に対応していない(対応する版は {VERSION})",
                path.display(),
                baseline.version
            );
        }
        Ok(Some(baseline))
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory).with_context(|| format!("{} を作れない", directory.display()))?;
        }
        let text = serde_json::to_string_pretty(self)? + "\n";
        fs::write(path, text).with_context(|| format!("ベースライン {} に書けない", path.display()))
    }

    /// 記録した報告の件数
    pub fn finding_count(&self) -> usize {
        self.findings.iter().map(|entry| entry.count).sum()
    }

    /// 記録した報告を除く。(残った報告, 除いた件数, 記録にあるがもう無い件数) を返す。
    /// `checked_files` は、一部だけを検査したときの検査したファイル(全てを検査したなら None)。
    /// 一部だけなら、もう無い件数は、検査したファイルと、消えたファイルの分だけ数える
    pub fn apply(
        &self,
        root: &Path,
        findings: Vec<FileFinding>,
        checked_files: Option<&[PathBuf]>,
    ) -> (Vec<FileFinding>, usize, usize) {
        let mut paths = RelativePaths::new(root);
        let (kept, recorded, remaining_counts) = match_findings(self.findings.iter(), &mut paths, findings);
        let checked_paths: Option<BTreeSet<String>> =
            checked_files.map(|files| files.iter().map(|path| paths.get(path)).collect());
        let is_stale = |path: &String| match &checked_paths {
            Some(checked_paths) => checked_paths.contains(path) || !root.join(path).exists(),
            None => true,
        };
        let stale_count = remaining_counts
            .iter()
            .filter(|((path, ..), count)| **count > 0 && is_stale(path))
            .map(|(_, count)| count)
            .sum();
        (kept, recorded.len(), stale_count)
    }

    /// もう報告されない記録を除いたベースライン。新しい報告は加えない。
    /// (ベースライン, 除いた件数, 記録に無い報告の件数) を返す。
    /// `findings` は、設定の対象を全て検査した報告
    pub fn pruned(&self, root: &Path, findings: Vec<FileFinding>) -> (Baseline, usize, usize) {
        let (kept, recorded, _) = match_findings(self.findings.iter(), &mut RelativePaths::new(root), findings);
        let baseline = Baseline::from_findings(root, &recorded);
        let removed = self.finding_count() - baseline.finding_count();
        (baseline, removed, kept.len())
    }

    /// 報告を (記録に無い報告, 記録にある報告) に分ける。言語サーバーが、記録にある報告を情報として出すのに使う
    pub fn split(&self, root: &Path, findings: Vec<FileFinding>) -> (Vec<FileFinding>, Vec<FileFinding>) {
        // ファイルごとに呼ばれるので、報告のあるファイルの記録だけを突き合わせる
        let mut paths = RelativePaths::new(root);
        let files: BTreeSet<String> = findings
            .iter()
            .map(|file_finding| paths.get(&file_finding.path))
            .collect();
        let entries = self.findings.iter().filter(|entry| files.contains(&entry.path));
        let (kept, recorded, _) = match_findings(entries, &mut paths, findings);
        (kept, recorded)
    }
}

/// 報告を記録と突き合わせる。(記録に無い報告, 記録にある報告, 突き合わせ後に残った記録の件数) を返す
fn match_findings<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    paths: &mut RelativePaths,
    findings: Vec<FileFinding>,
) -> (Vec<FileFinding>, Vec<FileFinding>, BTreeMap<Key, usize>) {
    let mut remaining_counts: BTreeMap<Key, usize> = entries
        .map(|entry| {
            let key = (
                entry.path.clone(),
                entry.identifier.clone(),
                entry.rule.as_str(),
                entry.word.clone(),
            );
            (key, entry.count)
        })
        .collect();
    let (recorded, kept): (Vec<FileFinding>, Vec<FileFinding>) =
        findings.into_iter().partition(
            |file_finding| match remaining_counts.get_mut(&paths.key(file_finding)) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    true
                }
                _ => false,
            },
        );
    (kept, recorded, remaining_counts)
}
