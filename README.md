# yogolint

用語(yōgo)+ lint。名前そのものが、本ツールが検出する悪い命名の例である。

命名規則 lint が書式(camelCase など)を保証した後段で、**定義名を構成する単語が用語辞書にあるか**だけを検査する。設計は [docs/yogolint_minimam_spec.md](docs/yogolint_minimam_spec.md) を参照。

yogolint checks whether the words in definition names (functions, types, values, constants) are in term dictionaries: denied words, synonyms to avoid, unknown words, and part-of-speech positions. It runs after a naming-convention linter and looks only at vocabulary.

0.1.0 は第1段階の版(Rust のコードのみ、CLI の `check`・`words`・`dicts export`)。分野の違う6つの Rust リポジトリで、標準辞書＋ドメイン辞書での誤検出率は 0.2〜2% だった。0.5.0 から TypeScript(`.ts`・`.mts`・`.cts`・`.tsx`)、0.6.0 から Python(`.py`)、0.7.0 から Java(`.java`)も検査する。変更履歴は [CHANGELOG.md](CHANGELOG.md)。

## 動作の例

`src/order.ts`:

```ts
class OrderMgr {}
function retrieveOrder() {}
function printShukkaDate() {}
```

```console
$ yogolint check
src/order.ts:1:12  warning  OrderMgr         mgr: 禁止語 manager の異表記。「管理するもの」以上の意味がなく、無関係な処理が集まる(候補: 責務を表す名詞(Repository, Pool, Registry))  [denied-word]
src/order.ts:2:10  warning  retrieveOrder    retrieve → get を使う  [avoided-word]
src/order.ts:3:15  warning  printShukkaDate  shukka: 未知語  [unknown-word]
1 ファイル: エラー 0 件、警告 3 件、情報 0 件
```

書式(PascalCase・camelCase)はどれも正しい。yogolint は名前を語に分け、語ごとに辞書と照らす。`mgr` は禁止語、`retrieve` は避ける同義語、`shukka`(出荷)は辞書にない語になる。

`shukka` のような業務の用語は、ドメイン辞書に登録すれば報告されなくなる:

```toml
# dicts/domain.toml(yogolint.toml に dictionaries = ["dicts/domain.toml"] と書く)
version = 1
layer = "domain"

[[terms]]
word = "shukka"
pos = "noun"
ja = "出荷"
```

## 使い方

```sh
cargo install yogolint                     # crates.io から(Rust 1.90 以上)
cargo install --path crates/yogolint-cli   # このリポジトリから
```

実行ファイルは [GitHub Releases](https://github.com/suzukimitsuru/yogolint/releases) にもある(Linux の x86_64・aarch64、macOS の Apple Silicon・Intel。Windows の x86_64・aarch64 は 0.2.0 から)。展開して `yogolint` を PATH の通った場所に置く。

```sh
yogolint check [paths]            # 検査する(--format text|json|sarif、--max-warnings N、--diff origin/main)
yogolint baseline                 # 今ある報告を .yogolint-baseline.json に記録し、以後の check で除く(下の「既存のコードに導入する」)
yogolint words [paths]            # 未知語を出現回数の多い順に一覧する(--format toml でドメイン辞書の下書き)
yogolint dicts export             # 埋め込みの標準辞書を dicts/ に書き出す(--out、--layer、--force。下の「標準辞書を変える」)
yogolint lsp                      # 言語サーバーとして動く(エディタが起動する)
```

```text
src/order/model.rs:5:14  warning  OrderMgr    mgr: 禁止語 manager の異表記。…  [denied-word]
src/order/model.rs:9:3   warning  shukka_date shukka: 未知語                   [unknown-word]
```

終了コード: エラーが1件以上なら 1、警告だけなら 0(`--max-warnings` を超えたら 1)、設定や辞書の誤りは 2。

### 既存のコードに導入する(ベースライン)

既存のコードに yogolint を入れると、今ある名前がまとめて報告され、これから書く名前の違反が埋もれる。ベースラインは、今ある報告を記録しておき、**以後は新しい報告だけを出す**ためのファイルである。既存の名前は、都合のよいときに少しずつ直せる。

「動作の例」の `src/order.ts` で記録すると、報告は0件になる:

```console
$ yogolint baseline
.yogolint-baseline.json に 3 件の報告を記録した
$ yogolint check
1 ファイル: エラー 0 件、警告 0 件、情報 0 件(ベースラインに記録した 3 件を除く)
```

4行目に `class StockMgr {}` を足すと、それだけを報告する:

```console
$ yogolint check
src/order.ts:4:12  warning  StockMgr  mgr: 禁止語 manager の異表記。「管理するもの」以上の意味がなく、無関係な処理が集まる(候補: 責務を表す名詞(Repository, Pool, Registry))  [denied-word]
1 ファイル: エラー 0 件、警告 1 件、情報 0 件(ベースラインに記録した 3 件を除く)
```

- `.yogolint-baseline.json` はリポジトリにコミットし、手元と CI で同じものを使う。手で編集しない
- 記録は「ファイル・識別子・規則・語」の組と件数なので、行がずれても外れない。ファイルや識別子の名前を変えると、新しい報告として出る
- 記録した名前を直したら、`yogolint baseline` で記録し直してコミットする。直した分が残っていれば、`check` が知らせる
- 記録し直すと、その時点の報告を全て記録する。新しい違反まで記録しないよう、先に直しておく
- 使うのをやめるなら、`.yogolint-baseline.json` を消す

### GitHub のコードスキャンに載せる

`--format sarif` で SARIF 2.1.0 を出す。GitHub Actions で次のように上げると、リポジトリの Security タブと pull request に報告が載る。パスは実行したディレクトリからの相対パスになるので、リポジトリの根で実行する。

```yaml
permissions:
  contents: read
  security-events: write
steps:
  - uses: actions/checkout@v7
  # 終了コード 1(エラーの報告あり)でも上げる。2(設定や辞書の誤り)なら止める
  - run: yogolint check --format sarif > yogolint.sarif || [ $? -eq 1 ]
  - uses: github/codeql-action/upload-sarif@v4
    with:
      sarif_file: yogolint.sarif
      category: yogolint
```

重大度は error → error、warning → warning、info → note に対応する。ベースラインと `--diff` は SARIF でも効く。

### エディタで使う(言語サーバー)

`yogolint lsp` は、標準入出力で LSP を話す言語サーバーとして動く。開いている文書を保存前の内容で検査し、エディタの「問題」と波線に出す。設定はワークスペースのフォルダの `yogolint.toml` を使い、設定・辞書・ベースラインを変えれば検査し直す。ベースラインに記録した報告は、情報として出す。

VSCode では、拡張 [editors/vscode](editors/vscode) が言語サーバーを起動する。拡張は 0.4.0 から Visual Studio Marketplace(publisher `suzukimitsuru`)に公開する。VS Code が OS・CPU に合う版(実行ファイルを同梱)を選ぶ。GitHub Releases の VSIX(`yogolint-<版>-<プラットフォーム>.vsix`)から入れることもできる(拡張機能ビューの「…」→「VSIX からのインストール」)。

Neovim(0.11 以上)の例:

```lua
vim.lsp.config("yogolint", { cmd = { "yogolint", "lsp" }, filetypes = { "rust", "typescript", "typescriptreact", "python", "java" }, root_markers = { "yogolint.toml", ".git" } })
vim.lsp.enable("yogolint")
```

## 規則

| 規則 | 報告すること | 既定の重大度 |
| --- | --- | --- |
| `denied-word` | 禁止語(manager、info など) | 辞書の項目ごと |
| `denied-pattern` | 禁止パターン(data1 のような連番など。識別子全体に照合する) | 辞書の項目ごと |
| `avoided-word` | 避ける同義語・展開すべき略語(retrieve → get、cnt → count) | 辞書の項目ごと |
| `unknown-word` | 未知語 | warning |
| `compound-word` | 連結語(savefile → save_file) | warning |
| `short-word` | `min-word-length` 未満の語 | warning |
| `function-first-word-part-of-speech` | 関数名の先頭語の品詞 | warning |
| `type-last-word-part-of-speech` | 型名の末尾語の品詞 | info |
| `value-last-word-part-of-speech` | 値の名前の末尾語の品詞 | info |
| `constant-last-word-part-of-speech` | 定数名の末尾語の品詞 | info |
| `function-noun-verb-order` | 名詞＋動詞の語順の関数名(user_delete → delete_user) | warning |
| `non-ascii-identifier` | 英字以外を含む識別子(検査しない) | info |
| `syntax-error` | 構文エラー内の定義(検査しない) | info |

## 設定 `yogolint.toml`

項目名は全て kebab-case で書く。

```toml
languages = ["rust", "typescript", "python", "java"]   # 既定は対応する全ての言語。.tsx も typescript に含む
include = ["src/**"]
exclude = ["**/generated/**"]
kinds = ["function", "type", "value", "constant"]
builtin-dictionaries = ["verbs", "nouns", "abbrev", "deny", "english", "tech"]   # 埋め込み辞書のうち使う層
dictionaries = ["dicts/domain.toml"]                          # 同じ層の埋め込み辞書を置き換える
allow-compound-words = false
min-word-length = 2
allow-single-letter = ["i", "j", "k", "n", "x", "y"]
ignore-words = []
ignore-paths = []

# 規則ごとの設定。重大度(error / warning / info / none)だけなら1行で書く。none で報告しない。
# denied-word・denied-pattern・avoided-word は、指定すると辞書の項目ごとの重大度を上書きする
[rules]
unknown-word = "warning"
function-noun-verb-order = "warning"

# 文脈で意味が変わる禁止語(辞書で context-word = true の語。標準辞書では flag)は、ここに書いたときだけ禁止する
[rules.denied-word]
context-words = ["flag"]

# 品詞の規則は表にして、重大度と認める品詞(allow)を書ける。省いた項目は言語の慣習に従う
# Rust・Java の既定値は、関数名の先頭語が全ての品詞、値の名前の末尾語が名詞と前置詞。TypeScript・Python の関数名の先頭語は動詞と述語接頭辞。
# Rust でも動詞で始まる名前だけにするなら:
[rules.function-first-word-part-of-speech]
severity = "warning"
allow = ["verb", "prefix"]

[rules.value-last-word-part-of-speech]
severity = "info"
allow = ["noun", "preposition"]   # started_at、引数の from / to
```

品詞は verb / prefix / noun / adjective / adverb / preposition / determiner / conjunction / pronoun / interjection のいずれか。値・定数の名前がリポジトリの型名の最後の語で終われば、名詞とみなす(型 `Notify` の値 `notify`)。

行単位の抑止: `// yogolint-disable-next-line mgr`(語を省くと、次の行の全ての報告を抑止する)。Python では `# yogolint-disable-next-line mgr` と書く。

## 構成

```text
crates/yogolint-core   抽出・分割・正規化・照合(入出力なし)
  dicts/               埋め込みの標準辞書(verbs・nouns・abbrev・deny・english・tech)
  queries/rust/        tree-sitter-rust 同梱の tags.scm を補う names.scm
  queries/typescript/  tree-sitter-typescript 同梱の tags.scm を補う names.scm
  queries/python/      Python の定義の names.scm(tree-sitter-python 同梱の tags.scm は使わない)
  queries/java/        Java の定義の names.scm(tree-sitter-java 同梱の tags.scm は使わない)
crates/yogolint-cli    yogolint コマンド(言語サーバーを含む)
editors/vscode         VSCode 拡張(yogolint lsp を起動する)
dicts/domain.toml      このリポジトリ自身のドメイン辞書(yogo を例外として登録)
```

## ドメイン辞書の作り方

```bash
yogolint words --format toml > dicts/domain.toml
```

下書きから略語・誤字の行を消し(展開すべき略語は abbrev 層の avoid へ)、品詞(pos)と訳語(ja)を確かめてから、`yogolint.toml` の `dictionaries` に加える。

テストの名前に課題番号を入れる(`testLang100`)なら、課題の接頭辞をドメイン辞書の `[numbers]` の表に書く。接頭辞の後ろの数字を連番として報告しなくなる:

```toml
[numbers]
issue = ["lang", "jira"]
```

## 標準辞書を変える(`yogolint dicts export`)

標準辞書は実行ファイルに埋め込んであり、そのままでは中身を見ることも変えることもできない。`yogolint dicts export` は、標準辞書を TOML ファイルに書き出し、**中身を確かめたり、層ごと自分の辞書に差し替えたりする**ためのコマンドである。書き出しただけでは検査に使われない。

次の用途なら、書き出さなくてよい:

- 業務の用語を許す → ドメイン辞書に登録する
- 禁止語や避ける同義語を足す → ドメイン辞書に `[[deny]]` の項目や、`[[terms]]` の `avoid` を書く
- 特定の語だけ、禁止語や避ける同義語として報告しない → `yogolint.toml` の `ignore-words` に書く(禁止語は、ドメイン辞書に登録しても報告される)
- ある層を全く使わない → `yogolint.toml` の `builtin-dictionaries` から外す

標準辞書にある禁止語の理由・候補・重大度を書き換えるなど、層の今の中身を変えるときに書き出す(同じ禁止語をドメイン辞書に書いても、標準辞書の項目が使われる)。禁止語の層(deny)を変える手順:

1. 変える層だけを書き出す

   ```console
   $ yogolint dicts export --layer deny
   dicts/deny.toml
   ```

2. `dicts/deny.toml` を編集する
3. `yogolint.toml` に `dictionaries = ["dicts/deny.toml"]` と書く。既にドメイン辞書があれば並べて書く。以後は、埋め込みの deny 層の代わりにこのファイルを使う
4. `dicts/deny.toml` と `yogolint.toml` をコミットする

差し替えた層には、yogolint の版を上げても標準辞書の更新が届かない。そのため、変えない層は `dictionaries` に書かない。版を上げたら、新しい標準辞書を別のフォルダに書き出して差分を見て、要る変更を写す:

```sh
yogolint dicts export --layer deny --out new-dicts
diff dicts/deny.toml new-dicts/deny.toml
```

同名のファイルがあれば、上書きせずに終了コード 1 で終わる。`--force` を付けると上書きし、編集した内容は失われる。

## ライセンス

MIT または Apache-2.0 のいずれか([LICENSE-MIT](LICENSE-MIT)、[LICENSE](LICENSE))。

標準辞書の english 層(`crates/yogolint-core/dicts/english.toml`)は、[ESDB](https://github.com/en-wl/wordlist)(English Speller Database)から `tools/esdb-to-toml.py` で生成した。ESDB の著作権表示(Copyright 2000-2026 by Kevin Atkinson)と許諾条件は、同ファイルの先頭にある。
