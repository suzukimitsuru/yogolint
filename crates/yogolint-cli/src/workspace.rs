//! 設定・辞書と、それらを置いたディレクトリ。CLI と言語サーバーが共有する。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use yogolint_core::dict::DictFile;
use yogolint_core::extract::Extraction;
use yogolint_core::{Config, Dictionary, Language, Linter, Severity};

use crate::baseline;
use crate::files::{self, Filter, SourceFile};
use crate::output::FileFinding;

const CONFIG_FILE: &str = "yogolint.toml";

pub struct Workspace {
    pub base_dir: PathBuf,
    pub config: Config,
    pub dictionary: Dictionary,
}

/// 抽出済みのファイル: (パス, 言語, ソース, 抽出結果)
type Extracted = (PathBuf, Language, String, Extraction);

impl Workspace {
    /// CLI: 指定の設定ファイル、無ければカレントディレクトリの yogolint.toml、それも無ければ既定値
    pub fn load(config_path: Option<&Path>) -> Result<Workspace> {
        match config_path {
            Some(path) => Workspace::from_config(read_config(path)?, parent_dir(path)),
            None => Workspace::load_dir(Path::new(".")),
        }
    }

    /// ディレクトリの yogolint.toml。無ければ既定値で、そのディレクトリを基準にする
    pub fn load_dir(directory: &Path) -> Result<Workspace> {
        let path = directory.join(CONFIG_FILE);
        let config = if path.is_file() {
            read_config(&path)?
        } else {
            Config::default()
        };
        Workspace::from_config(config, directory.to_path_buf())
    }

    fn from_config(config: Config, base_dir: PathBuf) -> Result<Workspace> {
        let mut user_files = Vec::new();
        for dictionary in &config.dictionaries {
            let path = base_dir.join(dictionary);
            let text = fs::read_to_string(&path).with_context(|| format!("辞書 {} を読めない", path.display()))?;
            user_files.push(DictFile::parse(&path.display().to_string(), &text)?);
        }
        let dictionary = Dictionary::load(&config.builtin_dictionaries, &user_files)?;
        config.validate(&dictionary).map_err(anyhow::Error::msg)?;
        Ok(Workspace {
            base_dir,
            config,
            dictionary,
        })
    }

    pub fn languages(&self) -> Result<Vec<Language>> {
        self.config
            .languages
            .iter()
            .map(|name| Language::from_name(name).with_context(|| format!("未対応の言語: {name}")))
            .collect()
    }

    pub fn filter(&self) -> Result<Filter> {
        Filter::new(&self.base_dir, &self.config, &self.languages()?)
    }

    /// ベースラインのファイル(設定の `baseline`。無ければ既定の名前)
    pub fn baseline_path(&self) -> PathBuf {
        let name = self.config.baseline.as_deref().unwrap_or(baseline::DEFAULT_FILE);
        if self.base_dir == Path::new(".") {
            PathBuf::from(name)
        } else {
            self.base_dir.join(name)
        }
    }

    /// 対象ファイルを全て検査し、(報告, 検査したファイル) を返す。
    pub fn check(&self, paths: &[PathBuf]) -> Result<(Vec<FileFinding>, Vec<PathBuf>)> {
        let roots = if paths.is_empty() {
            vec![self.base_dir.clone()]
        } else {
            paths.to_vec()
        };
        let sources = files::collect(&roots, &self.filter()?)?;
        let (linter, extracted) = self.extract_all(&sources)?;
        // 2回目: 検査する
        let mut findings = Vec::new();
        for (path, language, source, extraction) in &extracted {
            let file_findings = linter.check_extraction(*language, source, extraction);
            findings.extend(file_findings.into_iter().map(|finding| FileFinding {
                path: path.clone(),
                finding,
            }));
        }
        Ok((findings, sources.into_iter().map(|source| source.path).collect()))
    }

    /// 対象ファイルの全ての型名を集めた検査器(言語サーバーが、開いた文書の検査に使う)
    pub fn linter_with_type_names(&self) -> Result<Linter> {
        let sources = files::collect(std::slice::from_ref(&self.base_dir), &self.filter()?)?;
        Ok(self.extract_all(&sources)?.0)
    }

    /// 1回目: 全てのファイルから定義名を抽出し、型名を集める(値の名前が型名で終われば名詞とみなすため)
    fn extract_all(&self, sources: &[SourceFile]) -> Result<(Linter, Vec<Extracted>)> {
        let mut linter = Linter::new(self.config.clone(), self.dictionary.clone());
        let mut extracted = Vec::new();
        for SourceFile { path, language } in sources {
            let source = match fs::read_to_string(path) {
                Ok(source) => source,
                Err(error) => {
                    eprintln!("yogolint: {} を読めない: {error}", path.display());
                    continue;
                }
            };
            let extraction = linter.extract(*language, &source).map_err(anyhow::Error::msg)?;
            linter.add_type_names(&extraction);
            extracted.push((path.clone(), *language, source, extraction));
        }
        Ok((linter, extracted))
    }
}

/// 重大度 none の規則を除いた報告
pub fn reported(findings: Vec<FileFinding>) -> Vec<FileFinding> {
    findings
        .into_iter()
        .filter(|finding| finding.finding.severity != Severity::None)
        .collect()
}

fn read_config(path: &Path) -> Result<Config> {
    let text = fs::read_to_string(path).with_context(|| format!("設定 {} を読めない", path.display()))?;
    Config::from_toml(&text).with_context(|| format!("設定 {} が不正", path.display()))
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}
