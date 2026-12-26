# yogolint-core

[yogolint](https://github.com/suzukimitsuru/yogolint) の中核のライブラリ。定義名の抽出(tree-sitter)・単語分割・正規化・用語辞書との照合を行い、報告(`Finding`)の列を返す。ファイル入出力は持たない。

標準辞書(verbs・nouns・abbrev・deny・english・tech の6層)をバイナリに埋め込む。english 層は [ESDB](https://github.com/en-wl/wordlist) から生成した(著作権表示は `dicts/english.toml` の先頭)。

yogolint の CLI のための内部用のクレートで、API は版によらず予告なく変わる。1.0.0 の後も、互換を守る対象に含めない。

The core library of yogolint (the `yogolint` CLI). It is published only because the CLI depends on it; its API is internal and may change without notice in any release.

## ライセンス

MIT または Apache-2.0 のいずれか(LICENSE-MIT、LICENSE)。
