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
    base: Option<PathBuf>,
    known: HashMap<PathBuf, String>,
}

impl RelativePaths {
    fn new(base_dir: &Path) -> RelativePaths {
        RelativePaths {
            base: base_dir.canonicalize().ok(),
            known: HashMap::new(),
        }
    }

    fn get(&mut self, path: &Path) -> String {
        if let Some(relative) = self.known.get(path) {
            return relative.clone();
        }
        let absolute = path.canonicalize().ok();
        let relative = match (&self.base, &absolute) {
            (Some(base), Some(absolute)) => absolute.strip_prefix(base).unwrap_or(path),
            _ => path,
        };
        let relative = display_path(relative);
        self.known.insert(path.to_path_buf(), relative.clone());
        relative
    }

    fn key(&mut self, item: &FileFinding) -> Key {
        (
            self.get(&item.path),
            item.finding.identifier.clone(),
            item.finding.rule.as_str(),
            item.finding.word.clone(),
        )
    }
}

impl Baseline {
    /// 報告から作る。同じ内容なら同じファイルになるよう、鍵の順に並べる
    pub fn from_findings(base_dir: &Path, findings: &[FileFinding]) -> Baseline {
        let mut paths = RelativePaths::new(base_dir);
        let mut counts: BTreeMap<Key, (Rule, usize)> = BTreeMap::new();
        for item in findings {
            counts.entry(paths.key(item)).or_insert((item.finding.rule, 0)).1 += 1;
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
    pub fn len(&self) -> usize {
        self.findings.iter().map(|entry| entry.count).sum()
    }

    /// 記録した報告を除く。(残った報告, 除いた件数, 記録にあるがもう無い件数) を返す。
    /// もう無い件数は、検査したファイルの分だけ数える
    pub fn apply(
        &self,
        base_dir: &Path,
        findings: Vec<FileFinding>,
        checked_files: &[PathBuf],
    ) -> (Vec<FileFinding>, usize, usize) {
        let mut paths = RelativePaths::new(base_dir);
        let (kept, recorded, remaining) = match_findings(self.findings.iter(), &mut paths, findings);
        let checked: BTreeSet<String> = checked_files.iter().map(|path| paths.get(path)).collect();
        let stale = remaining
            .iter()
            .filter(|((path, ..), _)| checked.contains(path))
            .map(|(_, count)| count)
            .sum();
        (kept, recorded.len(), stale)
    }

    /// もう報告されない記録を除いたベースライン。新しい報告は加えない。
    /// (ベースライン, 除いた件数, 記録に無い報告の件数) を返す。
    /// `findings` は、設定の対象を全て検査した報告
    pub fn pruned(&self, base_dir: &Path, findings: Vec<FileFinding>) -> (Baseline, usize, usize) {
        let (kept, recorded, _) = match_findings(self.findings.iter(), &mut RelativePaths::new(base_dir), findings);
        let baseline = Baseline::from_findings(base_dir, &recorded);
        let removed = self.len() - baseline.len();
        (baseline, removed, kept.len())
    }

    /// 報告を (記録に無い報告, 記録にある報告) に分ける。言語サーバーが、記録にある報告を情報として出すのに使う
    pub fn split(&self, base_dir: &Path, findings: Vec<FileFinding>) -> (Vec<FileFinding>, Vec<FileFinding>) {
        // ファイルごとに呼ばれるので、報告のあるファイルの記録だけを突き合わせる
        let mut paths = RelativePaths::new(base_dir);
        let files: BTreeSet<String> = findings.iter().map(|item| paths.get(&item.path)).collect();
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
    let mut remaining: BTreeMap<Key, usize> = entries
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
    let (recorded, kept): (Vec<FileFinding>, Vec<FileFinding>) = findings.into_iter().partition(|item| match remaining
        .get_mut(&paths.key(item))
    {
        Some(count) if *count > 0 => {
            *count -= 1;
            true
        }
        _ => false,
    });
    (kept, recorded, remaining)
}
