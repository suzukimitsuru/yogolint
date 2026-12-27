# yogolint

用語(yōgo)+ lint。名前そのものが、本ツールが検出する悪い命名の例である。

命名規則 lint が書式(camelCase など)を保証した後段で、**定義名を構成する単語が用語辞書にあるか**だけを検査する。設計は [docs/yogolint_minimam_spec.md](docs/yogolint_minimam_spec.md) を参照。

yogolint checks whether the words in definition names (functions, types, values, constants) are in term dictionaries: denied words, synonyms to avoid, unknown words, and part-of-speech positions. It runs after a naming-convention linter and looks only at vocabulary.

- **対応する言語**: Rust、TypeScript(`.ts`・`.mts`・`.cts`・`.tsx`)、Python(`.py`)、Java(`.java`)
- **使い方**: VSCode の拡張だけで始められる(「[VSCode で始める](#vscode-で始める)」)。CI などでは `yogolint` コマンドを使う(「[コマンドラインで使う](#コマンドラインで使う)」)。設定・辞書・ベースラインは、どちらも同じファイルを使う
- **変更履歴**: [CHANGELOG.md](CHANGELOG.md)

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

`shukka` のような業務の用語は、**ドメイン辞書**に登録すれば報告されなくなる。yogolint を使う作業の中心は、この辞書を育てることである:

```toml
# .yogolint/dicts/domain.toml
version = 1
layer = "domain"

[[terms]]
word = "shukka"
pos = "noun"
description = "出荷"
```

## VSCode で始める

拡張に `yogolint` の実行ファイルが入っているので、ほかに入れる物は無い。設定も辞書も無しで始められる。

1. 拡張機能ビューで `yogolint` を検索し、publisher が `suzukimitsuru` の拡張を入れる([Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=suzukimitsuru.yogolint))
2. 対応する言語のファイルを開く。名前に波線が付き、「問題」パネルに報告が出る
3. 業務の用語が未知語と報告されたら、波線にカーソルを置いてクイックフィックス(`Ctrl+.`・macOS では `Cmd+.`)を開き、「shukka を名詞としてドメイン辞書に加える」を選ぶ

次の作業は、コマンドパレット(`Ctrl+Shift+P`・macOS では `Cmd+Shift+P`)から実行する。クイックフィックスとこれらのコマンドは、0.9.0 からある。

| したいこと | コマンド |
| --- | --- |
| 開いていないファイルも検査する | yogolint: ワークスペースを検査 |
| 未知語を多い順に見て、まとめて辞書を作る | yogolint: 未知語を一覧して辞書に加える |
| 今ある報告を記録し、新しい報告だけを直していく | yogolint: ベースラインを記録する |
| 検査する言語やファイル、規則の重大度を変える | yogolint: 設定とドメイン辞書を作る |
| 標準辞書の中身を確かめる | yogolint: 標準辞書を書き出す(参照用) |

それぞれの詳しい使い方は、[拡張の README](editors/vscode/README.md) にある。

拡張は [GitHub Releases](https://github.com/suzukimitsuru/yogolint/releases) の VSIX(`yogolint-<版>-<プラットフォーム>.vsix`)からも入れられる(拡張機能ビューの「…」→「VSIX からのインストール」)。

## コマンドラインで使う

[GitHub Releases](https://github.com/suzukimitsuru/yogolint/releases) から OS・CPU に合う実行ファイル(Linux・macOS・Windows の x86_64 と aarch64)を取り、展開して `yogolint` を PATH の通った場所に置く。Rust 1.90 以上があれば、cargo でも入れられる:

```sh
cargo install yogolint
```

リポジトリの根で `yogolint check` を実行すると、「動作の例」のように報告が出る。

| コマンド | 働き |
| --- | --- |
| `yogolint check [paths]` | 検査する。`--format text\|json\|sarif`、`--max-warnings N`(警告が N 件を超えたら終了コード 1)、`--diff origin/main`(そこから変えた行だけを報告する) |
| `yogolint words [paths]` | 未知語を出現回数の多い順に一覧する。`--format toml` でドメイン辞書の下書きを出す(「[ドメイン辞書の作り方](#ドメイン辞書の作り方)」) |
| `yogolint baseline` | 今ある報告を記録し、以後の `check` で除く。`--prune` なら、直した分だけを記録から除く(「[既存のコードに導入する](#既存のコードに導入するベースライン)」) |
| `yogolint dicts export` | 標準辞書を参照用に書き出す(「[標準辞書を見る・変える](#標準辞書を見る変えるyogolint-dicts-export)」) |
| `yogolint lsp` | 言語サーバーとして動く。エディタが起動する |

終了コードは、エラーが1件以上なら 1、警告だけなら 0(`--max-warnings` を超えたら 1)、設定や辞書の誤りは 2。

## ファイルの置き場所

yogolint が使うファイルは、名前と置き場所が決まっている(0.8.0 から。前の版からの移し方は [CHANGELOG.md](CHANGELOG.md))。どれも、要るときだけ作ればよい。無ければ既定の設定と標準辞書だけで検査する。

```text
yogolint.toml              設定
.yogolint/
  baseline.json            ベースライン(今ある報告の記録)
  dicts/
    domain.toml            ドメイン辞書(業務の用語。yogolint が読む辞書ファイルはこれだけ)
    general/               標準辞書の書き出し先(参照用。yogolint は読まない)
```

- `yogolint.toml` と `.yogolint/` は、リポジトリの根に置く。下位のディレクトリで実行しても、親をたどって、どちらかが最初に見つかったディレクトリを根とする
- `yogolint.toml`・`baseline.json`・`domain.toml` は、リポジトリにコミットして共有する。`.` で始まる `.yogolint/` は、macOS の Finder や `ls` では既定で見えないので、コミットを忘れないようにする
- `general/` はいつでも作り直せるので、コミットしなくてよい。`.gitignore` に次の行を書く:

  ```text
  .yogolint/dicts/general/
  ```

## ドメイン辞書の作り方

ドメイン辞書は `.yogolint/dicts/domain.toml` の1ファイルである。VSCode では、クイックフィックスか「yogolint: 未知語を一覧して辞書に加える」で1語ずつ加える。コマンドラインでは、下書きをまとめて作る:

```bash
yogolint words --format toml > domain-draft.toml
```

下書きから略語・誤字の項目を消し、品詞(`pos`)を確かめ、説明(`description`)に訳語などを書いてから、`.yogolint/dicts/domain.toml` に写す。初めてなら、下書きをそのまま移してよい。

使っている `domain.toml` へ直に書き出してはいけない。シェルが先に中身を空にし、登録済みの語を失う。また、下書きに並ぶのは未知語だけで、登録済みの語は入らない。

### 略語を展開させる

展開すべき略語は、正しい語の項目の `avoid` に書く(以下の例では、ファイルの先頭の `version` と `layer` を省く):

```toml
[[terms]]
word = "shipment"
pos = "noun"
avoid = ["shpmt"]
```

### 数字を含む語を登録する

yogolint は名前を数字の所でも分けるので、規格名の `jis8` は、そのままでは連番か、数字を除いた `jis` の未知語になる:

```ts
const jis8 = 1;
function printJis8Text() {}
```

```console
$ yogolint check
src/text.ts:1:7   error    jis8           連番は意図を表さない(候補: 違いを表す語)  [denied-pattern]
src/text.ts:2:15  warning  printJis8Text  jis: 未知語  [unknown-word]
1 ファイル: エラー 1 件、警告 1 件、情報 0 件
```

数字まで含めて1つの語なら、数字ごと `word` に書く。上の報告は2件とも出なくなる:

```toml
[[terms]]
word = "jis8"
pos = "noun"
description = "8ビットの JIS コード"
```

後ろの数字がいろいろに変わる語は、1つずつ登録せずに `[numbers]` の表に書く。例えば、テストの名前に課題番号を入れる(`testLang100`)なら、課題の接頭辞を書く。接頭辞の後ろの数字を連番として報告しなくなる:

```toml
[numbers]
issue = ["lang", "jira"]
```

`version = ["…"]` と書けば、後ろの数字を版とみなす。どちらも、数字の付かない語は普通の語として判定する。

## 既存のコードに導入する(ベースライン)

既存のコードに yogolint を入れると、今ある名前がまとめて報告され、これから書く名前の違反が埋もれる。ベースラインは、今ある報告を記録しておき、**以後は新しい報告だけを出す**ためのファイルである。既存の名前は、都合のよいときに少しずつ直せる。VSCode では「yogolint: ベースラインを記録する」で同じファイルを作れる。

「動作の例」の `src/order.ts` で記録すると、報告は0件になる:

```console
$ yogolint baseline
.yogolint/baseline.json に 3 件の報告を記録した
$ yogolint check
1 ファイル: エラー 0 件、警告 0 件、情報 0 件(ベースラインに記録した 3 件を除く)
```

4行目に `class StockMgr {}` を足すと、それだけを報告する:

```console
$ yogolint check
src/order.ts:4:12  warning  StockMgr  mgr: 禁止語 manager の異表記。「管理するもの」以上の意味がなく、無関係な処理が集まる(候補: 責務を表す名詞(Repository, Pool, Registry))  [denied-word]
1 ファイル: エラー 0 件、警告 1 件、情報 0 件(ベースラインに記録した 3 件を除く)
```

- `.yogolint/baseline.json` はリポジトリにコミットし、手元と CI で同じものを使う。手で編集しない
- 記録は「ファイル・識別子・規則・語」の組と件数なので、行がずれても外れない。ファイルや識別子の名前を変えると、新しい報告として出る
- 記録した名前を直したら、`yogolint baseline --prune` で直した分だけを記録から除き、コミットする。直した分や、消したファイルの分が残っていれば、`check` が知らせる
- `--prune` を付けない `yogolint baseline` は、その時点の報告を全て記録し直す。新しい違反まで記録してしまうので、初めて導入するときだけ使う
- 使うのをやめるなら、`.yogolint/baseline.json` を消す

## GitHub のコードスキャンに載せる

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

## 他のエディタで使う(言語サーバー)

`yogolint lsp` は、標準入出力で LSP を話す言語サーバーとして動く。VSCode の拡張も、これを起動している。開いている文書を保存前の内容で検査し、設定・辞書・ベースラインを変えれば検査し直す。ベースラインに記録した報告は、情報として出す。

Neovim(0.11 以上)の例:

```lua
vim.lsp.config("yogolint", { cmd = { "yogolint", "lsp" }, filetypes = { "rust", "typescript", "typescriptreact", "python", "java" }, root_markers = { "yogolint.toml", ".yogolint", ".git" } })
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
| `short-word` | `min-word-length` 未満の語。1文字の名前は、使う範囲が狭ければ報告しない(下の `short-name-max-lines`) | warning |
| `function-first-word-part-of-speech` | 関数名の先頭語の品詞 | warning |
| `type-last-word-part-of-speech` | 型名の末尾語の品詞 | info |
| `value-last-word-part-of-speech` | 値の名前の末尾語の品詞 | info |
| `constant-last-word-part-of-speech` | 定数名の末尾語の品詞 | info |
| `function-noun-verb-order` | 名詞＋動詞の語順の関数名(user_delete → delete_user) | warning |
| `non-ascii-identifier` | 英字以外を含む識別子(検査しない) | info |
| `syntax-error` | 構文エラーのため検査しなかった定義・行 | info |

## 設定 `yogolint.toml`

項目名は全て kebab-case で書く。

```toml
languages = ["rust", "typescript", "python", "java"]   # 既定は対応する全ての言語。.tsx も typescript に含む
include = ["src/**"]
exclude = ["**/generated/**"]
kinds = ["function", "type", "value", "constant"]
builtin-dictionaries = ["verbs", "nouns", "abbrev", "deny", "english", "tech"]   # 埋め込み辞書のうち使う層
allow-compound-words = false
min-word-length = 2
allow-single-letter = ["i", "j", "k", "n", "x", "y"]          # どこで使っても許す1文字
short-name-max-lines = 3                                      # クロージャの引数とローカル変数は、宣言した行から最後に使う行までがこの行数以内なら1文字を許す。0 なら許さない
ignore-words = []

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

`.gitignore` に当たるファイルと、次のディレクトリの中は、設定に書かなくても検査しない。中のファイルやディレクトリを `yogolint check` に直に指定すれば検査する:

- `node_modules`
- `Cargo.toml`・`pom.xml` の隣の `target`、`build.gradle`・`build.gradle.kts` の隣の `build`
- `CACHEDIR.TAG`(cargo などが付ける、作り直せるファイルの印)か `pyvenv.cfg`(Python の仮想環境)があるディレクトリ

品詞は verb / prefix / noun / adjective / adverb / preposition / determiner / conjunction / pronoun / interjection のいずれか。値・定数の名前がリポジトリの型名の最後の語で終われば、名詞とみなす(型 `Notify` の値 `notify`)。

行単位の抑止: `// yogolint-disable-next-line mgr`(語を省くと、次の行の全ての報告を抑止する)。Python では `# yogolint-disable-next-line mgr` と書く。

## 標準辞書を見る・変える(`yogolint dicts export`)

標準辞書は実行ファイルに埋め込んであり、検査にはいつもこれを使う。`yogolint dicts export` は、**標準辞書の中身を確かめる**ために、参照用の読み取り専用のファイルを書き出すコマンドである。VSCode では「yogolint: 標準辞書を書き出す(参照用)」が同じ働きをする。

```console
$ yogolint dicts export --layer deny
.yogolint/dicts/general/deny.toml
```

- `--layer` を省くと、6つの層(verbs・nouns・abbrev・deny・english・tech)を全て書き出す
- 書き出したファイルを、yogolint は読み込まない。編集しても検査は変わらない
- 同じ名前のファイルは上書きする。yogolint の版を上げたら、もう一度書き出せば新しくなる

標準辞書の判定を変えるには、次のようにする:

- 業務の用語を許す → ドメイン辞書に `[[terms]]` の項目を書く。標準辞書が「避ける同義語」とする語(`check` など)も、登録すれば報告しない
- 禁止語や避ける同義語を足す → ドメイン辞書に `[[deny]]` の項目や、`[[terms]]` の `avoid` を書く
- 標準の禁止語の理由・候補・重大度を変える → ドメイン辞書に、同じ語の `[[deny]]` の項目を書く
- 特定の語だけ、禁止語や避ける同義語として報告しない → `yogolint.toml` の `ignore-words` に書く(禁止語は、ドメイン辞書の `[[terms]]` に登録しても報告される)
- ある層を全く使わない → `yogolint.toml` の `builtin-dictionaries` から外す

例えば、標準の禁止語 manager をエラーにするには、書き出した `deny.toml` の項目をドメイン辞書に写し、変えたい所を直す。同じ語なら、標準辞書の項目は `avoid`(異表記)や `position` も含めて使われなくなるので、項目を丸ごと写す:

```toml
# .yogolint/dicts/domain.toml
[[deny]]
word = "manager"
reason = "責務を表す名前にする(チームの命名の方針)"
suggest = "Repository, Pool, Registry"
avoid = ["mgr", "management"]
position = "last"
kinds = ["type"]
severity = "error"
```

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
.yogolint/dicts/domain.toml  このリポジトリ自身のドメイン辞書(yogo を例外として登録)
```

## 版と互換

版の付け方は [Semantic Versioning](https://semver.org/lang/ja/) に従う。1.0.0 からは、次の物をメジャー版まで変えない(項目を足すのはマイナー版):

- 設定・辞書・ベースラインの書き方と置き場所、規則名
- コマンドと引数、終了コード、JSON・SARIF の出力の項目
- VSCode 拡張の設定名とコマンドの ID

次の物は、マイナー版で変わる:

- 標準辞書の語と、抽出・判定の改善。**版を上げると報告が増えることがある。** CI で件数を固定したいなら、yogolint の版を固定するか、ベースラインを使う
- text 形式の報告の形と、文の言い回し。機械で読むなら JSON を使う
- 最低対応の Rust の版

`yogolint-core` クレートの API は、版によらず予告なく変わる。CLI のための内部用のクレートである。

設定や辞書に知らない項目があれば、書き間違いとみなして止まる(終了コード 2)。新しい版で足した項目を使うと、それより古い版では読めない。CLI と VSCode 拡張は、同じ版にそろえる。

## ライセンス

MIT または Apache-2.0 のいずれか([LICENSE-MIT](LICENSE-MIT)、[LICENSE](LICENSE))。

標準辞書の english 層(`crates/yogolint-core/dicts/english.toml`)は、[ESDB](https://github.com/en-wl/wordlist)(English Speller Database)から `tools/esdb-to-toml.py` で生成した。ESDB の著作権表示(Copyright 2000-2026 by Kevin Atkinson)と許諾条件は、同ファイルの先頭にある。
