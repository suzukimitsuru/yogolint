# 変更履歴

版の付け方は [Semantic Versioning](https://semver.org/lang/ja/) に従う。0.x の間は、設定・辞書の書き方や規則名が版ごとに変わりうる。

## 未公開

- VSCode 拡張にアイコンを付けた

## 0.4.0(2026年12月3日)

- 言語サーバー `yogolint lsp` を足した。開いている文書を保存前の内容で検査し、エディタに報告する。ベースラインに記録した報告は情報として出す
- VSCode 拡張を足した(`editors/vscode`)。Visual Studio Marketplace に公開し、GitHub Releases にも、実行ファイルを同梱した OS・CPU ごとの VSIX を添付する

## 0.3.0(2026年12月3日)

- `yogolint baseline` を足した。今ある報告をベースラインに記録し、以後の `check` で除く。記録は「ファイル・識別子・規則・語」の組なので、行がずれても外れない
- `check --diff <ref>` を足した。参照と HEAD の分岐点から変えた行の定義だけを報告する
- JSON の要約に `baselined`(ベースラインで除いた件数)と `stale_baseline`(記録にあるがもう報告されない件数)を足した
- `check --format sarif` を足した。SARIF 2.1.0 を出し、GitHub のコードスキャンに載せられる
- JSON の報告の位置に `end_column`(範囲の終わりの次の列)を足した

## 0.2.0(2026年12月2日)

- Windows に対応した。CI で Windows のテストを行い、実行ファイル(x86_64・aarch64)を配る
- 報告のパスの区切りを、OS によらず `/` にそろえた

## 0.1.0(2026年12月2日)

第1段階の版。Rust のコードの定義名を、用語辞書と照合する。

- コマンド: `check`(text・JSON)、`words`(text・JSON・ドメイン辞書の下書きの TOML)、`dicts export`
- 抽出: tree-sitter で関数・型・値・定数の定義名を取り出す。trait 実装の中の名前は外部で決まるので検査しない
- 規則: denied-word・denied-pattern・avoided-word・unknown-word・compound-word・short-word・function-first-word-part-of-speech・type- / value- / constant-last-word-part-of-speech・function-noun-verb-order・non-ascii-identifier・syntax-error
- 標準辞書: verbs・nouns・abbrev・deny と、一般の英単語の english(ESDB から生成)・技術用語の tech の6層
- 設定: `yogolint.toml`(項目名は kebab-case)。`[rules]` で規則ごとの重大度と、品詞の規則が認める品詞を変えられる。文脈で意味が変わる禁止語(flag)は `[rules.denied-word]` の `context-words` で選んだときだけ禁止する
- Rust の命名の慣習: getter・コンストラクタ・コンビネータの名前、標準ライブラリの用語(drop・clone など)、テスト関数を考慮する
- 対応: macOS・Linux(Windows は未確認)。最低対応の Rust は 1.90
