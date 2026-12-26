//! 設定・辞書と、それらを置いたディレクトリ(根)。CLI と言語サーバーが共有する。
//!
//! 関連ファイルの名前と置き場所は固定する。
//!
//! ```text
//! yogolint.toml              設定
//! .yogolint/baseline.json    ベースライン
//! .yogolint/dicts/domain.toml  ドメイン辞書(読む辞書はこれだけ)
//! .yogolint/dicts/general/   標準辞書の書き出し先(参照用。読まない)
//! ```

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use yogolint_core::dict::DictFile;
use yogolint_core::extract::Extraction;
use yogolint_core::{Config, Dictionary, Language, Layer, Linter, Severity};

use crate::files::{self, Filter, SourceFile};
use crate::output::FileFinding;

pub const CONFIG_FILE: &str = "yogolint.toml";
const DIRECTORY: &str = ".yogolint";
pub const BASELINE_FILE: &str = ".yogolint/baseline.json";
pub const DOMAIN_DICTIONARY_FILE: &str = ".yogolint/dicts/domain.toml";
/// 標準辞書の書き出し先
pub const REFERENCE_DICTIONARIES: &str = ".yogolint/dicts/general";
/// 0.7.0 までのベースラインの名前
pub const OLD_BASELINE_FILE: &str = ".yogolint-baseline.json";

pub struct Workspace {
    pub root: PathBuf,
    pub config: Config,
    pub dictionary: Dictionary,
}

/// 抽出済みのファイル: (パス, 言語, ソース, 抽出結果)
pub type Extracted = (PathBuf, Language, String, Extraction);

impl Workspace {
    /// CLI: 指定の設定ファイル、無ければカレントディレクトリから親をたどって見つけた根の設定
    pub fn load(config_path: Option<&Path>) -> Result<Workspace> {
        match config_path {
            Some(path) => Workspace::from_config(read_config(path)?, parent_directory(path)),
            None => Workspace::load_directory(&current_root()?),
        }
    }

    /// 根の yogolint.toml。無ければ既定値で、そのディレクトリを基準にする
    pub fn load_directory(directory: &Path) -> Result<Workspace> {
        let path = directory.join(CONFIG_FILE);
        let config = if path.is_file() {
            read_config(&path)?
        } else {
            Config::default()
        };
        Workspace::from_config(config, directory.to_path_buf())
    }

    fn from_config(config: Config, root: PathBuf) -> Result<Workspace> {
        let old_baseline = root.join(OLD_BASELINE_FILE);
        if old_baseline.is_file() {
            bail!(
                "{} は 0.8.0 で {BASELINE_FILE} に変わった。ファイルを移す",
                old_baseline.display()
            );
        }
        let domain = read_domain_dictionary(&root.join(DOMAIN_DICTIONARY_FILE))?;
        let dictionary = Dictionary::load(&config.builtin_dictionaries, domain.as_ref())?;
        config.validate(&dictionary).map_err(anyhow::Error::msg)?;
        Ok(Workspace {
            root,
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
        Filter::new(&self.root, &self.config, &self.languages()?)
    }

    pub fn baseline_path(&self) -> PathBuf {
        in_directory(&self.root, BASELINE_FILE)
    }

    /// 対象ファイルを全て検査し、(報告, 検査したファイル) を返す。
    pub fn check(&self, paths: &[PathBuf]) -> Result<(Vec<FileFinding>, Vec<PathBuf>)> {
        let roots = if paths.is_empty() {
            vec![self.root.clone()]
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

    /// 対象ファイルの全ての型名を集めた検査器と、抽出した対象ファイル(言語サーバーが使う)
    pub fn linter_with_type_names(&self) -> Result<(Linter, Vec<Extracted>)> {
        let sources = files::collect(std::slice::from_ref(&self.root), &self.filter()?)?;
        self.extract_all(&sources)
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

/// ディレクトリから親をたどり、yogolint.toml か .yogolint/ が最初に見つかったディレクトリまでの段数
fn root_depth(directory: &Path) -> Option<usize> {
    directory
        .ancestors()
        .position(|ancestor| ancestor.join(CONFIG_FILE).is_file() || ancestor.join(DIRECTORY).is_dir())
}

/// ディレクトリを含む根。見つからなければ、そのディレクトリ
pub fn find_root(directory: &Path) -> PathBuf {
    root_depth(directory)
        .and_then(|depth| directory.ancestors().nth(depth))
        .unwrap_or(directory)
        .to_path_buf()
}

/// カレントディレクトリを含む根。報告のパスを短くするため、`.`・`..`・`../..` の形で返す
fn current_root() -> Result<PathBuf> {
    let current_directory = std::env::current_dir().context("カレントディレクトリが分からない")?;
    Ok(match root_depth(&current_directory) {
        None | Some(0) => PathBuf::from("."),
        Some(depth) => std::iter::repeat_n("..", depth).collect(),
    })
}

/// 標準辞書を書き出すディレクトリ
pub fn reference_dictionaries_directory(config_path: Option<&Path>) -> Result<PathBuf> {
    let root = match config_path {
        Some(path) => parent_directory(path),
        None => current_root()?,
    };
    Ok(in_directory(&root, REFERENCE_DICTIONARIES))
}

/// `./` を付けずにつなぐ
fn in_directory(directory: &Path, name: &str) -> PathBuf {
    if directory == Path::new(".") {
        PathBuf::from(name)
    } else {
        directory.join(name)
    }
}

/// ドメイン辞書。ファイルが無ければ None
fn read_domain_dictionary(path: &Path) -> Result<Option<DictFile>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("辞書 {} を読めない", path.display())),
    };
    let file = DictFile::parse(&path.display().to_string(), &text)?;
    if file.layer != Layer::Domain {
        bail!(
            "{} の layer が {} になっている。利用者の辞書は layer = \"domain\" にする(標準辞書の層は差し替えられない)",
            path.display(),
            file.layer.as_str()
        );
    }
    Ok(Some(file))
}

fn read_config(path: &Path) -> Result<Config> {
    let text = fs::read_to_string(path).with_context(|| format!("設定 {} を読めない", path.display()))?;
    Config::from_toml(&text).with_context(|| format!("設定 {} が不正", path.display()))
}

fn parent_directory(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}
