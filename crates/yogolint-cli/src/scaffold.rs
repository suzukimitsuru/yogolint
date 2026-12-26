//! 利用者のファイルのひな形と、標準辞書の書き出し。CLI と言語サーバーが共有する。

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use yogolint_core::Layer;
use yogolint_core::dict::builtin_text;

use crate::workspace::{CONFIG_FILE, DOMAIN_DICTIONARY_FILE};

/// 新しい設定。項目は全てコメントにして、既定値のまま始められるようにする
const CONFIG_TEMPLATE: &str = concat!(
    "# yogolint の設定。書かない項目は既定値になる。使う項目の行頭の `# ` を消して書き換える。\n",
    "# 全ての項目の説明: ",
    env!("CARGO_PKG_REPOSITORY"),
    r##"#設定-yogolinttoml

# 検査する言語
# languages = ["rust", "typescript", "python", "java"]

# 検査するファイルと、検査しないファイル。このファイルのあるフォルダからの相対パスで書く(例: "src/**"、"**/generated/**")
# include = []
# exclude = []

# どの規則でも報告しない語
# ignore-words = []

# 規則ごとの重大度(error / warning / info / none)
# [rules]
# unknown-word = "warning"
"##
);

/// 辞書の初めに要る項目
pub const DOMAIN_DICTIONARY_HEADER: &str = "version = 1\nlayer = \"domain\"\n";

const DOMAIN_DICTIONARY_EXAMPLE: &str = r#"
# 業務の用語を登録する。登録した語は、未知語として報告しない。例:
#
# [[terms]]
# word = "shukka"
# pos = "noun"            # 品詞。noun(名詞)・verb(動詞)・adjective(形容詞)など
# description = "出荷"    # 訳語や説明
"#;

/// 根に設定とドメイン辞書を作る。既にあるファイルは変えない。作ったファイルの名前を返す
pub fn create_files(root: &Path) -> Result<Vec<&'static str>> {
    let dictionary = format!("{DOMAIN_DICTIONARY_HEADER}{DOMAIN_DICTIONARY_EXAMPLE}");
    let mut created_files = Vec::new();
    for (name, text) in [
        (CONFIG_FILE, CONFIG_TEMPLATE),
        (DOMAIN_DICTIONARY_FILE, dictionary.as_str()),
    ] {
        let path = root.join(name);
        if write_new(&path, text).with_context(|| format!("{} を作れない", path.display()))? {
            created_files.push(name);
        }
    }
    Ok(created_files)
}

/// ファイルが無ければ書く。書いたら true
fn write_new(path: &Path, text: &str) -> io::Result<bool> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => file.write_all(text.as_bytes()).map(|()| true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// 標準辞書のある層
pub fn reference_layers() -> Vec<Layer> {
    Layer::ALL
        .into_iter()
        .filter(|layer| builtin_text(*layer).is_some())
        .collect()
}

/// 標準辞書を、参照用の読み取り専用のファイルとして書き出す。書いたファイルのパスを返す
pub fn write_references(directory: &Path, layers: &[Layer]) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(directory).with_context(|| format!("{} を作れない", directory.display()))?;
    let mut paths = Vec::new();
    for layer in layers {
        let path = directory.join(layer.file_name());
        let header = format!(
            "# yogolint {} の標準辞書({} 層)。参照用で、yogolint はこのファイルを読み込まない。\n# 語を足す・変えるには、.yogolint/dicts/domain.toml に書く。\n",
            env!("CARGO_PKG_VERSION"),
            layer.as_str()
        );
        let text = builtin_text(*layer).unwrap_or_default();
        write_read_only(&path, &format!("{header}{text}")).with_context(|| format!("{} に書けない", path.display()))?;
        paths.push(path);
    }
    Ok(paths)
}

/// 読み取り専用のファイルを書く。前に書いたファイルがあれば置き換える
fn write_read_only(path: &Path, text: &str) -> io::Result<()> {
    if path.exists() {
        // Windows では、読み取り専用のファイルを消せない
        #[cfg(windows)]
        {
            let mut permissions = fs::metadata(path)?.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            fs::set_permissions(path, permissions)?;
        }
        fs::remove_file(path)?;
    }
    fs::write(path, text)?;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yogolint_core::Config;
    use yogolint_core::dict::DictFile;

    #[test]
    fn templates_are_valid_and_show_default_values() {
        let default = format!("{:?}", Config::default());
        assert_eq!(format!("{:?}", Config::from_toml(CONFIG_TEMPLATE).unwrap()), default);
        // 項目の行頭の `# ` を消しても、既定値と同じになる
        let is_entry =
            |line: &str| line.starts_with('[') || line.split_once(" = ").is_some_and(|(key, _)| !key.contains(' '));
        let text: String = CONFIG_TEMPLATE
            .lines()
            .filter_map(|line| line.strip_prefix("# ").filter(|line| is_entry(line)))
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(text.lines().count(), 6, "{text}");
        let config = Config::from_toml(&text).unwrap();
        assert_eq!(config.languages, Config::default().languages);
        assert!(config.include.is_empty() && config.exclude.is_empty() && config.ignore_words.is_empty());

        // 辞書の例も、`# ` を消せば読める
        let example: String = DOMAIN_DICTIONARY_EXAMPLE
            .lines()
            .filter_map(|line| line.strip_prefix("# ").filter(|line| is_entry(line)))
            .map(|line| format!("{line}\n"))
            .collect();
        let dictionary = DictFile::parse("domain.toml", &format!("{DOMAIN_DICTIONARY_HEADER}{example}")).unwrap();
        assert_eq!(dictionary.terms[0].word, "shukka");
    }
}
