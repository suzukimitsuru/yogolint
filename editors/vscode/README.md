# yogolint for VS Code

[yogolint](https://github.com/suzukimitsuru/yogolint) は、定義名(関数・型・値・定数の名前)を構成する単語を用語辞書と照合し、禁止語・避ける同義語・未知語・品詞の誤りを報告する lint です。この拡張は、開いている文書を保存前の内容で検査し、「問題」パネルと波線に出します。

- 対応する言語: Rust、TypeScript(`.ts`・`.mts`・`.cts`・`.tsx`)、Python(`.py`)、Java(`.java`)
- 検査の設定は、ワークスペースのフォルダの `yogolint.toml` を CLI と共有します。設定・辞書・ベースラインを変えれば検査し直します
- ベースライン(`yogolint baseline`)に記録した報告は、情報として出します

## 設定

| 設定 | 既定値 | 働き |
| --- | --- | --- |
| `yogolint.enable` | `true` | 検査するか |
| `yogolint.path` | `""` | yogolint の実行ファイルのパス。空なら拡張に同梱のものを使い、同梱が無ければ PATH の `yogolint` を使う |

規則と `yogolint.toml` の書き方は、[yogolint の README](https://github.com/suzukimitsuru/yogolint#readme) にあります。
