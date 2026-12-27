# 命名用語lint 最小構成設計書(tree-sitter + cspell辞書形式)

Nov 20, 2026 · @鈴木 充

## 目的と範囲

命名規則lintが書式(camelCaseなど)を保証した後段で、**定義名を構成する単語が用語辞書にあるか**だけを検査するCLIを作る。書式は検査せず、語彙だけを見る。名称は `yogolint` とする。

提供形態は **CLI** と **VSCode拡張(「問題」パネルへの報告)** の2つで、検査の中核は共通とする。実装言語は Rust とする(理由は「実装言語の比較」)。

- 対象: 関数・メソッド・クラス・インタフェース・型・変数・フィールド・引数・定数の**定義箇所**。
- 対象外: 参照箇所(外部ライブラリの名前を含む)、コメント、文字列リテラル。これらはcspellに任せる。
- 最小構成(第1段階)の言語: Rust のみ(yogolint 自身を検査できる)。第2段階で TypeScript、Python、Java を足す(TypeScript は 0.5.0、Python は 0.6.0、Java は 0.7.0)。他の言語はクエリファイルを足して増やす。

前段に置く命名規則lint(ここで書式は保証済みとみなす):

| 言語 | 前段の命名規則lint |
| --- | --- |
| TypeScript / JavaScript | @typescript-eslint/naming-convention |
| Python | Ruff の pep8-naming 規則(N) |
| Java | Checkstyle の命名チェック |
| Go | golangci-lint(revive の var-naming) |
| Rust | rustc の non\_snake\_case / non\_camel\_case\_types 警告 |
| C# | .editorconfig の命名規則 |

前段の無い言語では、後述の分割規則をそのまま使う。書式の乱れは分割結果の未知語として現れる。

## 全体構成

&#91;embedded content: termlint の処理の流れ · 5段 + 設定・辞書\]

処理は上から下へ一方向に流れ、辞書が効くのは④照合だけである。辞書はTOMLで書く。

## 定義名の抽出

tree-sitterの**タグ用クエリ(tags.scm)の流儀**をそのまま使い、足りない変数・引数・フィールドだけを自前の `names.scm` で補う。

- 多くのtree-sitter文法は `tags.scm` を同梱し、`@definition.function`・`@definition.class` などと名前の `@name` を捕捉する。これを再利用すれば、関数・クラス・メソッドのクエリは書かずに済む。
- 変数・引数・フィールド・定数は `tags.scm` に無いことが多い。`queries/<言語>/names.scm` に同じ捕捉名で追加する。
- 捕捉名から「種別(kind)」を決め、照合時の品詞位置の検査に使う。

| 捕捉名 | 種別 | 先頭語の期待 | 末尾語の期待 |
| --- | --- | --- | --- |
| @definition.function / .method | function | 動詞または述語接頭辞 | — |
| @definition.class / .interface / .type | type | — | 名詞 |
| @definition.variable / .field / .parameter | value | — | 名詞 |
| @definition.constant | constant | — | 名詞 |

`names.scm` の例(TypeScript):

```scheme
(variable_declarator name: (identifier) @name) @definition.variable
(required_parameter pattern: (identifier) @name) @definition.parameter
(public_field_definition name: (property_identifier) @name) @definition.field
```

- 実装はNode.js + `web-tree-sitter`(WASM文法)と Rust + tree-sitter(ネイティブ)のうち、Rust + tree-sitter を採る。クエリファイルは各文法のcrateと一緒にバイナリへ組み込む。
- 1ファイルを1回だけ構文解析し、全種別を取る。同じ位置の重複捕捉は1件にまとめる。
- 名前が外部で決まる定義は抽出しない。Rust では trait 実装(`impl Trait for X`)の中のメソッド・関連型・関連定数で、名前は trait 側で決まり、実装側は参照に当たる。trait の定義側(`trait Shape { fn area(&self); }`)は検査する。

## 単語分割

cspellと同じく「区切り文字 → 大小文字の境界 → 数字」の順に分割する。それでも辞書に無い塊だけを、辞書を使って連結語として分解する。

分割規則(上から順に適用):

1. 前後の `_` と `$` を除く(`__init__` → `init`)。
2. 辞書に数字込みで登録された語(`utf8`・`i18n`・`md5` など)を先に丸ごと取り出す。
3. 区切り文字 `_` `-` `$` `.` で分割する。
4. 小文字の後に大文字が来たら分割する(`parseJson` → parse / Json)。
5. 大文字の連続の後に「大文字+小文字」が来たら、最後の大文字の前で分割する(`HTMLInput` → HTML / Input)。
6. 数字は区切りとして捨てる(`camel2snake` → camel / snake)。
7. 全語を小文字にする。そ元の列位置は報告用に保持する。
8. 辞書に無い塊は、連結語として分解を試みる(下記)。

| 識別子 | 分割結果 |
| --- | --- |
| parseJson | parse / json |
| HTMLInput | html / input |
| getUtf8Octets | get / utf8 / octets |
| MAX\_RETRY\_COUNT | max / retry / count |
| **init** | init |
| savefileas | save / file / as(連結語) |

連結語の扱い:

- 前段の命名lintで書式は揃っているので、連結語は分割後の1つの塊の中にしか現れない。
- 全層の辞書を使って動的計画法で分解する(語数が最小、1語は2文字以上)。分解できたら連結語とみなす。
- 扱いは設定 `allow-compound-words` で決める。既定は `false` で、「区切って書く」よう警告する。
- 分解できない塊は未知語とする。

識別子の分割は研究上も完全な解法がなく、略語や固有名詞で誤ることがある([Spiral](https://www.theoj.org/joss-papers/joss.00653/10.21105.joss.00653.pdf))。誤分割は、その語を辞書に登録して直す運用とする。

## 辞書形式

**TOMLを唯一の原本**とし、品詞・定義・対語・避ける同義語・重大度を持たせる。

辞書は7層に分ける。

| 層 | ファイル例 | 内容 |
| --- | --- | --- |
| domain | .yogolint/dicts/domain.toml | ユビキタス言語。利用者が書く唯一の辞書ファイル |
| verbs | verbs.toml | 汎用動詞(付録A) |
| nouns | nouns.toml | 汎用・技術名詞(id, url, json, list など) |
| abbrev | abbrev.toml | 許す略語と、展開すべき略語(cnt → count) |
| deny | deny.toml | 禁止語と禁止パターン(付録B) |
| english | english.toml | 一般の英単語(約 7.9 万語、変化形を含む)。ESDB から生成する(下記) |
| tech | tech.toml | 一般の英語辞書に無いが、分野を問わずコードで使う技術用語(stdin・mutex・symlink・usize など) |

english・tech 層は大量の語を持つ一般の層で、他の層に無い語だけを許す。他の層に同じ語があれば、その層の品詞を使う(english の品詞を足さない)。

english 層の作り方:

- [ESDB](https://github.com/en-wl/wordlist)(English Speller Database。SCOWL の後継)から、`tools/esdb-to-toml.py` で生成する。手で編集しない。
- 大きさ(よく使われる度合い)60 以下の米語。60 は作者が綴りの誤りが無いと確かめた大きさ。70 は誤検出率が 1〜3 ポイント下がるが、略語と同じ綴りの語(ident・prog・combi)が増えるので採らない。
- 品詞は ESDB の基本品詞を使う(名詞・動詞・形容詞・副詞・前置詞・接続詞・限定詞・代名詞・間投詞)。
- 略語・接頭辞・接尾辞・縮約形・固有名詞(人名・地名・商標など)は除く。数詞(two・third)は含む。
- 2文字の語は、よく使う機能語(an・as・at・be・by・do・go・he・if・in・is・it・me・my・no・of・on・or・so・to・up・we)だけにする。op・re・hi・us のような略語と同じ綴りの語を許さないため。
- 3文字以上で略語と同じ綴りになる英単語(res・pat・cap・lit・var など 21 語)は、abbrev 層の avoid に登録して展開を求める(res → result)。正規の語は名詞にして、位置を問わず報告する。
- ライセンス: ESDB の著作権表示(Copyright 2000-2026 by Kevin Atkinson。MIT に似た寛容な条件)を english.toml の先頭に残す。大きさ 80 以下の米語の一覧なので、追加の条件は無い。
- バイナリは約 1.2 MB 大きくなる(5.5 MB → 6.8 MB)。

語と品詞だけを持つ大量の語は、`[words]` の表に品詞ごとの一覧で書ける:

```toml
version = 1
layer = "tech"

[words]
noun = ["mutex", "stdin", "symlink"]
adjective = ["async", "mut"]
```

TOMLの形式:

```toml
# crates/yogolint-core/dicts/verbs.toml
version = 1
layer = "verbs"

[[terms]]
word = "get"
pos = "verb"
description = "手元にある値を返す。副作用なし"
pair = ["set"]
avoid = ["retrieve", "obtain"]
severity = "warning"    # avoid の語を使ったときの重大度

[[terms]]
word = "order"
pos = "noun"
description = "注文。顧客が確定した購入の申し込み"
forms = ["orders"]

[[deny]]
word = "manager"
reason = "責務が不明で、無関係な処理が集まる"
suggest = "責務を表す名詞(Repository, Pool など)"
avoid = ["mgr"]
position = "last"       # 末尾語のときだけ検査する
kinds = ["type"]
severity = "warning"

[[deny]]
word = "flag"
reason = "何が真なのか語らない"
suggest = "isXxx, hasXxx"
context-word = true     # 文脈で意味が変わる禁止語。設定の context-words に書いたときだけ禁止する

[[patterns]]
regex = '^[a-z]+\d+$'
reason = "連番は意図を表さない"
severity = "error"
```

後ろに数字が付くと意味を持つ語は、`[numbers]` の表に数字の意味ごとに書く。語と、すぐ後ろの数字(`_` を挟んでもよい)の組は連番とみなさず、版・課題番号を指す1つの名詞として判定する。数字の付かない語は普通の語として判定する(`[numbers]` に書いても許す語にはならない)。1文字の語(`v`)は、前に別の語があるときだけ組にする(`v2` だけの名前は連番のまま):

```toml
# 標準辞書(tech 層)
[numbers]
version = ["java", "py", "python", "since", "v"]   # 版(JAVA_9・PY36・DeprecatedSince20・ResponseV2)

# プロジェクトのドメイン辞書(commons-lang の場合)
[numbers]
issue = ["lang", "jira", "jdk"]                     # 課題番号(testLang100・testLANG_831・JDK8326627)
```

TOML から cspell 用の `.txt` を生成するコマンド `yogolint build-dict` は、まだ無い。将来の拡張とする(「## 正式版(1.0.0)までの計画」の C2)。

- 同じ語が複数の層にあれば、denyが優先、次にdomainが優先する。同じ禁止語が domain 層と deny 層にあれば、domain 層の項目を使う。domain 層の `[[terms]]` に登録した語は、標準辞書の避ける同義語(`avoid`)に当たっても報告しない。domain 層の `avoid` に書いた語は報告する。

## 照合規則と重大度

1語ごとに「禁止 → 避ける同義語 → 許可層 → 連結語 → 未知語」の順に判定し、最初に当たった規則で結果を決める。禁止は常に許可より優先する。

照合前の正規化:

- 小文字にする。
- 原形に戻す。`forms` に登録した変化形を先に見て、次に規則変化(-s / -es / -ies / -ed / -ing)を外して試す。ただし語そのものが許可層にあれば、原形化した形で禁止語・避ける同義語を引かない(string を str、args を arg として扱わない)。
- 展開すべき略語(cnt → count)は、展開後の語を示して報告する。

判定順:

1. deny に一致 → 規則 `denied-word`、patterns に一致 → 規則 `denied-pattern`。重大度はその項目のもの。`position`・`kinds` の条件が合わなければ次へ進む。`context-word = true` の禁止語(文脈で意味が変わる禁止語)は、設定 `[rules.denied-word]` の `context-words` に書いたときだけ禁止する。
2. いずれかの層の `avoid` に一致 → 規則 `avoided-word`。正規の語を提案し、その項目の重大度。ただし正規の語が動詞・述語接頭辞のもの(`new` → create など)は、function種別の先頭語のときだけ検査する。略語の展開(cnt → count)など名詞の同義語は位置を問わない(実装時に変更。下記「実装で設計書から変えた点」)。
3. 許可層(domain・verbs・nouns・abbrev)に一致 → 合格。
4. 連結語として分解できた → 設定 `allow-compound-words` に従う。許さなければ規則 `compound-word`(既定は warning)。
5. どれにも当たらない → 未知語として規則 `unknown-word`(既定は warning)。ローマ字の語(kingaku など)もここで捕まる。

`min-word-length` 未満の語は、`allow-single-letter` に無ければ、辞書を引く前に規則 `short-word`(既定は warning)で報告する。辞書に冠詞として載る `a` も報告する。1文字の語を、使う場所によらず許す方法は `allow-single-letter` の1つにまとめる。クロージャの引数とローカル変数の1文字の名前は、宣言した行から最後に使う行までが `short-name-max-lines`(既定は 3)以内なら報告しない(0.9.0 から。「B11」の節)。

言語の標準ライブラリの用語は、標準辞書で避ける同義語に当たっても許す。Rust では次の7語(変化形の dropping なども含む)。標準辞書は言語に依らないので、言語の命名の慣習に持たせる。

| 語 | 標準辞書の提案 | Rust での意味 |
| --- | --- | --- |
| drop | remove | `Drop` トレイト(デストラクタを実行する) |
| clone | copy | `Clone` トレイト(`Copy` とは別の意味) |
| acquire | lock | `Semaphore::acquire`、原子操作の `Ordering::Acquire` |
| release | dispose | 原子操作の `Ordering::Release` |
| store | save | 原子操作の `load` と `store` |
| seek | search | `io::Seek` トレイト |
| display | show | `fmt::Display` トレイト、`Path::display` |

並行処理と関係の無いコードの `release_resources`(本来は `dispose_resources`)も報告しなくなる。止めたいときは抑止コメントを使う。

`denied-word`・`denied-pattern`・`avoided-word` の重大度は辞書の項目ごとに決める。設定 `[rules]` で指定すると、全ての項目の重大度を上書きする(`none` で報告しない)。

品詞と語順の検査(5規則。重大度と認める品詞は設定 `[rules]` で変えられる):

| 規則 | 検査すること | 既定の重大度 | 認める品詞(Rust の既定値) |
| --- | --- | --- | --- |
| `function-first-word-part-of-speech` | function種別の**先頭語**の品詞 | warning | 全ての品詞(Rust では検査しない) |
| `type-last-word-part-of-speech` | type種別の**末尾語**の品詞 | info | noun |
| `value-last-word-part-of-speech` | value種別の**末尾語**の品詞 | info | noun / preposition |
| `constant-last-word-part-of-speech` | constant種別の**末尾語**の品詞 | info | noun |
| `function-noun-verb-order` | function種別の**名詞＋動詞の語順** | warning | — |

- 先頭語は `pos: verb` または述語接頭辞(is / has / can / should / to、Rust の変換慣習の from / as / into / with)にする。
  - 言語の慣習で広げる。Rust では getter をフィールド名で書き(API Guidelines の C-GETTER)、フィールド名はどの品詞でも始まりうる(`in_bounds`、`only_matching`)。コンストラクタは `new`・`empty`、コンビネータは `and_then`・`or` のように書く。そのため Rust では先頭語の品詞を問わない(既定の `allow` は全ての品詞)。名詞＋動詞の語順の規則は残す。動詞で始まる名前だけにするには、`function-first-word-part-of-speech` の `allow` を `["verb", "prefix"]` にする。
- 末尾語は `pos: noun` にする。value種別は前置詞で終わってもよい(`started_at`、引数の `from` / `to`)。前置詞を許さないなら、`value-last-word-part-of-speech` の `allow` を `["noun"]` にする。
- value・constant種別の名前が述語接頭辞 is / has / can / should で始まるなら、真偽値の名前とみなして末尾語の品詞を検査しない(`is_active`、`hasChildren`)。前置詞を兼ねる変換の接頭辞(to / from / as / into / with)では緩めない。
  - ただし is・has の後ろに、名詞・形容詞を兼ねない動詞の原形が来たら報告する(`isTableExist` は英語では `tableExists` か `hasTable`)。
  - 分詞は報告しない。-ed・-ing で終わる語(`isEnabled`・`isLoading`・`hasChanged`)と、不規則な過去分詞(`isHidden`、原形と同じ形の `isSet`・`isRead`)。
  - can・should の後ろの動詞の原形(`shouldRetry`)は英語として正しいので報告しない。
  - 動詞を名詞として使う分野(`isRedraw` のイベント名、`hasAwait` の構文名)は、その語を名詞としてドメイン辞書に入れれば報告しない。
- value・constant種別の末尾語が、リポジトリの型名の最後の語と同じなら、その分野の名詞として使っているとみなして報告しない(型 `Notify` の値 `notify`、型 `Ready` の値 `ready`)。型名は、検査する全てのファイルから先に集める。型名そのものの末尾語は今までどおり検査する。
- 名詞＋動詞の語順: 先頭語が名詞(動詞・述語接頭辞を兼ねない語)で、2語目以降に動詞(名詞を兼ねない語)があれば報告し、動詞を先頭へ移した名前を置換候補に出す(`user_delete` → `delete_user`)。名詞で始まる関数名を許した代わりに、日本語の語順(ユーザー削除)をそのまま英語にした名前を捕まえる。`to` の後ろの動詞は不定詞(`worker_to_notify`)なので数えない。
- テスト関数(Rust では `#[test]`・`#[tokio::test]` などの属性が付いた関数)は、名前を文で書くので5規則とも検査しない。語彙の検査はする。
- 品詞は verb / prefix / noun / adjective / adverb / preposition / determiner / conjunction / pronoun / interjection のいずれか。知らない品詞名は設定の誤り(終了コード 2)とする。
- 英字以外を含む識別子は規則 `non-ascii-identifier`(info)、構文エラー内の定義の件数は規則 `syntax-error`(info)で報告する。

規則名は「何を報告するか」を kebab-case の名詞で表す。品詞は part-of-speech と略さずに書く(pos は標準辞書で position の略として避ける語にしているため)。

| 重大度 | 意味 | 終了コード |
| --- | --- | --- |
| error | 必ず直す | 1 |
| warning | 原則直す。理由があれば抑止する | 0(`--max-warnings` で変更可) |
| info | 参考として示す | 0 |
| none | 報告しない | 0 |

`--max-warnings` は、ESLint の利用者として慣れた同じ名前のオプションを参考にした。警告がその件数を超えたら終了コードを 1 にする。

抑止の方法:

- 行単位: `// yogolint-disable-next-line manager`(コメント記法は言語に合わせる)。ESLint の利用者として慣れた抑止コメント `eslint-disable-next-line` を参考にした。語を書けば、その語の報告だけを抑止する。
- 設定の `ignore-words`・`exclude`。
- 既存コード: `yogolint baseline` で現状の違反を記録し、以後は新しい違反だけを報告する。CIでは `--diff origin/main` で変更した定義だけを検査する(下記「baseline と --diff」)。

## 設定・CLI・出力

設定は `yogolint.toml` 1つ、コマンドは5つ、出力は text・JSON・SARIF の3形式とする。

```toml
# yogolint.toml(項目名は全て kebab-case)
languages = ["rust", "typescript", "python", "java"]
include = ["src/**"]
exclude = ["**/generated/**"]
kinds = ["function", "type", "value", "constant"]
builtin-dictionaries = ["verbs", "nouns", "abbrev", "deny", "english", "tech"]   # 埋め込み辞書のうち使う層
allow-compound-words = false
min-word-length = 2
allow-single-letter = ["i", "j", "k", "n", "x", "y"]
short-name-max-lines = 3
ignore-words = []

# 規則ごとの設定。重大度(error / warning / info / none)だけなら1行で書く。none で報告しない
[rules]
unknown-word = "warning"
function-noun-verb-order = "warning"

# 品詞の規則は表にして、重大度(severity)と認める品詞(allow)を書ける。省いた項目は言語の慣習に従う
[rules.function-first-word-part-of-speech]
severity = "warning"
allow = ["verb", "prefix", "noun", "adjective"]

[rules.value-last-word-part-of-speech]
severity = "info"
allow = ["noun", "preposition"]
```

- 判定の仕方を変えたいときは、コマンドの引数ではなく `yogolint.toml` の設定に書く。命名の方針はリポジトリで共有するもので、言語サーバー(VSCode)も同じファイルを読むため。引数は出力形式(`--format`)など実行ごとに変わるものに限る。
- 文脈で意味が変わる禁止語(辞書で `context-word = true` の語。標準辞書では flag)は、既定では禁止しない。CLI・OS のフラグのように正しい用語として使う分野があるため。禁止するリポジトリは、次のように設定に書く。辞書で `context-word = true` でない語を書けば、設定の誤り(終了コード 2)とする。

  ```toml
  [rules.denied-word]
  context-words = ["flag"]
  ```

- master・slave は、意味の曖昧さではなく包摂的な言葉づかいのために禁止するので、`context-word` にしない。端末の pty のように技術用語として避けられない場合は、抑止コメントか `ignore-words` を使う。
- 項目名は、規則名と同じく kebab-case で揃える。Rust のツールの設定(`Cargo.toml` の `rust-version`、`clippy.toml` の `avoid-breaking-exported-api`)に合わせる。
- `allow` を書けるのは品詞の規則だけで、他の規則に書けば設定の誤りとする。

| コマンド | 働き |
| --- | --- |
| yogolint check \[paths\] | 検査する。`--format text/json/sarif`、`--max-warnings N`、`--diff <ref>` |
| yogolint words \[paths\] | 未知語を出現回数の多い順に一覧する。ドメイン辞書づくりの起点。`--format toml` でドメイン辞書の下書きを出す(品詞は名詞と仮置き、説明は空) |
| yogolint baseline | 現状の違反をベースラインに記録する。--prune なら、もう報告されない記録だけを除く |
| yogolint lsp | 言語サーバーとして標準入出力で動く。エディタが起動する |
| yogolint dicts export | 埋め込みの標準辞書を、参照用に .yogolint/dicts/general/ へ書き出す。--layer |

text出力の例:

```text
src/order/model.ts:1:12    warning  OrderMgr        mgr: 禁止語 manager の異表記。「管理するもの」以上の意味がなく、無関係な処理が集まる(候補: 責務を表す名詞(Repository, Pool, Registry))  [denied-word]
src/order/model.ts:2:7     warning  shukkaDate      shukka: 未知語  [unknown-word]
src/order/service.ts:1:18  warning  getOrderInfo    info: data と同じ雑音語(候補: 取り除く、または中身を表す語)  [denied-word]
src/order/service.ts:2:10  warning  retrieveOrders  retrieve → get を使う  [avoided-word]
2 ファイル: エラー 0 件、警告 4 件、情報 0 件
```

- SARIFはGitHubのコードスキャン画面にそのまま載る。
- JSONはエディタ連携や自作ツール用とする。

## VSCode連携(「問題」パネルへの報告)

検査の中核を1つにして、CLIと言語サーバー(LSP)の2つの入口から呼ぶ。VSCode拡張は言語サーバーを起動し、コマンドと画面だけを持つ薄いクライアントにする。検査・集計・記録は言語サーバーが行う。

- 中核(core): 抽出・分割・正規化・照合を行い、`Finding`(ファイル、範囲、語、規則、重大度、メッセージ、置換候補)の列を返す。ファイル入出力を持たない。
- CLI: ファイルを読み、core の結果を text・JSON・SARIF に整形する。
- 言語サーバー `yogolint lsp`: 開いた文書の内容を受け取り、core の結果を `textDocument/publishDiagnostics` で送る。VSCodeはこれを「問題」パネルと波線で表示する。
- VSCode拡張: `vscode-languageclient` で `yogolint lsp` を起動する。設定は `yogolint.toml` を共有し、拡張の設定は実行ファイルのパスと有効・無効だけにする。

VSCodeのAPIを直接使わずLSPにするのは、同じサーバーをNeovimなど他のエディタでも使え、Rustで実装した場合も構成が変わらないためである。

| Finding の項目 | LSP の Diagnostic |
| --- | --- |
| 範囲 | range(識別子のうち該当する語の部分だけ) |
| 重大度 error / warning / info | severity Error / Warning / Information(none は送らない) |
| 規則(denied-word、unknown-word など。「照合規則と重大度」の各規則) | code |
| — | source は常に yogolint |
| 置換候補 | メッセージに表示。名前を変えるクイックフィックス(codeAction)は将来の拡張。未知語をドメイン辞書に加えるクイックフィックスはある(0.9.0 から。「B1〜B5」の節) |

再検査の契機:

- 文書が変わるたび(didChange、300ms程度まとめて)、その文書だけを再検査する。
- `yogolint.toml` と辞書TOMLの変更を監視し、変わったら開いている全文書を再検査する。
- 言語サーバーは、ふだんは開いている文書だけを扱う。開いていないファイルは、コマンドで頼まれたときに検査する(0.9.0 から。「B1〜B5」の節)。
- ベースラインに記録済みの違反は、エディタでは情報として表示する(CIでは報告しない)。

## 実装言語の比較

**Rust で実装する(2026年11月20日決定)。** CIで大きなリポジトリを毎回検査するなら、解析速度・並列化・単一バイナリ配布の差が効く。代わりに、VSCode拡張にはOS・CPUごとのバイナリを同梱する手間が増える。VSCode中心で小中規模のリポジトリだけなら、Node.js + web-tree-sitter でも十分に成り立つ。

| 観点 | Node.js + web-tree-sitter | Rust + tree-sitter |
| --- | --- | --- |
| 構文解析の速度 | WASMのため、Node.jsのネイティブ束縛より相当遅い(公式READMEの注意書き) | ネイティブで最速 |
| 並列処理 | 単一スレッド。並列化は worker\_threads ごとに文法を読み込む | ファイル単位で素直に並列化できる(rayon) |
| 文法の組み込み | 各文法の .wasm を同梱。tree-sitter.wasm と版を揃える必要がある | 各文法のcrateを依存に足し、静的リンクする |
| CLIの配布 | npm。Node.jsの実行環境が必要 | 単一バイナリ(cargo / Homebrew / GitHub Releases) |
| VSCode拡張の配布 | 中核を拡張の中で動かせる。全OS共通のVSIX 1つ | 言語サーバーのバイナリをOS・CPUごとに作り、プラットフォーム別VSIXで同梱する |
| 言語サーバーの部品 | vscode-languageserver(成熟) | tower-lsp 系、または lsp-server |
| 開発の速さ | 速い。拡張と同じ言語で書ける | 初期は遅い。型と所有権で設計の誤りは早く出る |
| 先例 | 多くのVSCode拡張 | ast-grep(Rustの中核 + LSP + VSCode拡張 + Node向けnapi束縛)、rust-analyzer |

Rustでの構成:

```text
yogolint/
  crates/yogolint-core   抽出・分割・正規化・照合(入出力なし)
  crates/yogolint-cli    check / words / baseline / dicts / lsp を持つ単一バイナリ
  crates/yogolint-core/queries/<言語>/names.scm
  editors/vscode         TypeScript の薄いクライアント(vscode-languageclient)
```

参考: Node.jsでの構成(不採用):

```text
yogolint/
  packages/core     抽出・分割・正規化・照合
  packages/cli      CLI と lsp サブコマンド
  packages/vscode   拡張。LSP経由でも core の直接呼び出しでもよい
  queries/<言語>/names.scm
```

どちらでも、クエリファイル・辞書TOML・設定ファイル・LSPの外向き仕様は同じになる。後から言語を移しても、利用者側は変わらない。

## 名称 yogolint について

正式名を `yogolint` とする(2026年11月20日決定)。日本語「用語(yōgo)」のローマ字 + lint で、用語辞書で定義名を検査するツールであることを表す。

**命名の悪い例として、意図的に採用する。** 本ツールの方針では、ローマ字の語は未知語として検出される。そのため自身のリポジトリでは、`yogolint` や `YogolintConfig` のような定義名をツール自身が未知語として報告する。これを導入時の実演と、例外登録の手本に使う。

- 綴りはヘボン式から長音記号を省いた形(yōgo → yogo)とする。かな入力式の yougolint は、英語圏で「you go」と読まれるので採らない。
- READMEの冒頭に「用語(yōgo)+ lint。名前そのものが、本ツールが検出する悪い命名の例である」と記す。
- 自リポジトリの `.yogolint/dicts/domain.toml` に `yogo` を登録し、`description` に例外にした理由を残す。

| 公開先 | yogolint の状況(2026年11月20日) |
| --- | --- |
| npm | 未登録 |
| crates.io | 未登録 |
| PyPI | 未登録 |
| GitHub | 該当なし |
| VSCode Marketplace | 該当なし |

検討した他の名称: termlint(PyPIに目的の近い同名ツールあり)、termslint(termlint と1文字違い)、symbollint(用語辞書の意味が伝わらない)、glosslint・horolint・yougolint。

## 付録A 汎用動詞辞書

44語を対で揃える。語そのものは許可で、「重大度」は**避ける同義語を使ったとき**の重大度を表す。同義語を置かない考え方はPowerShellの承認動詞に倣う。

| 語 | 品詞 | 定義 | 対語 | 避ける同義語 | 重大度 |
| --- | --- | --- | --- | --- | --- |
| get | 動詞 | 手元にある値・属性を返す。副作用なし、失敗しない | set | retrieve, obtain | 警告 |
| set | 動詞 | 値を丸ごと置き換える | get | assign | 警告 |
| find | 動詞 | 条件に合う1件を探す。無ければ null や空を返す | — | locate, lookup | 警告 |
| search | 動詞 | 条件に合う複数件を探し、集合を返す | — | seek | 情報 |
| fetch | 動詞 | ネットワークなど外部から取り込む。遅延・失敗あり | — | download, pull | 警告 |
| load | 動詞 | ファイル・DBなどの保存先から読み込む | save | — | — |
| save | 動詞 | 保存先へ書き出して永続化する | load | persist, store | 警告 |
| read | 動詞 | ストリームなどから順に読む | write | — | — |
| write | 動詞 | ストリームなどへ順に書く | read | — | — |
| create | 動詞 | 新しい資源を生成して返す | delete | make, generate, new | 警告 |
| build | 動詞 | 部品を組み立てて作る(Builder) | — | construct, assemble | 情報 |
| copy | 動詞 | 同じ内容の別物を作る | — | clone, duplicate | 情報 |
| add | 動詞 | 入れ物に要素を加える(位置は問わない) | remove | — | — |
| remove | 動詞 | 入れ物から要素を外す。要素自体は残る | add | eliminate, drop | 警告 |
| insert | 動詞 | 位置を指定して入れる | — | — | — |
| delete | 動詞 | 資源そのものを消す(永続データを含む) | create | erase, destroy, kill | 警告 |
| update | 動詞 | 既存の資源を部分的に変える | — | modify, change, edit, alter | 警告 |
| clear | 動詞・形容詞 | 中身を空にする。入れ物は残る | — | wipe, purge | 警告 |
| reset | 動詞 | 初期状態に戻す | — | reinit | 情報 |
| init | 動詞 | 初期化して使える状態にする | dispose | initialize, setup | 警告 |
| dispose | 動詞 | 保持している資源を解放する | init | release, free | 警告 |
| open | 動詞・形容詞 | 接続やハンドルを得て使える状態にする | close | — | — |
| close | 動詞・形容詞 | 接続やハンドルを閉じる | open | shut | 情報 |
| start | 動詞 | 処理・タスクを開始する | stop | begin, launch | 情報 |
| stop | 動詞 | 処理・タスクを止める | start | halt | 情報 |
| enable | 動詞 | 機能を有効にする | disable | activate | 情報 |
| disable | 動詞 | 機能を無効にする | enable | deactivate | 情報 |
| lock | 動詞 | 排他を得る | unlock | acquire | 情報 |
| show | 動詞 | 表示する | hide | display | 情報 |
| attach | 動詞 | 対象に付ける・関連づける | detach | — | — |
| register | 動詞 | 一覧や仕組みに登録する | unregister | enroll | 情報 |
| subscribe | 動詞 | 通知を購読する | unsubscribe | listen | 情報 |
| push | 動詞 | スタックの端に積む | pop | — | — |
| send | 動詞 | 相手へ送る | receive | transmit | 情報 |
| parse | 動詞 | 文字列を構造へ変える | format | — | — |
| format | 動詞 | 構造を文字列へ変える | parse | stringify | 情報 |
| to | 前置詞 | 型や形式を変える(toXxx の形で使う) | — | convert, transform | 情報 |
| validate | 動詞 | 検証し、不正なら例外やエラー結果を返す | — | verify, check | 警告 |
| compute | 動詞 | 入力から値を計算する。副作用なし | — | calc, calculate | 警告 |
| apply | 動詞 | 設定や変更を対象に反映する | revert | — | — |
| run | 動詞 | 処理を実行する | — | execute, exec, perform | 情報 |
| notify | 動詞 | 変化を相手に知らせる | — | inform | 情報 |
| is | 述語接頭辞 | 状態の真偽を返す(isEmpty) | — | — | — |
| has / can / should | 述語接頭辞 | 所有・可否・要否の真偽を返す(hasChildren, canEdit) | — | — | — |

create と new、init と initialize はどちらを正にするか組織ごとに決め、この表の「語」と「避ける同義語」を入れ替えて使う。

## 付録B 禁止語辞書

曖昧語は警告、紛らわしい命名はエラー、配慮語は方針次第とする。付録Bでは「定義」に**禁止の理由**、「対語」に**置換候補**を入れる(TOMLでは `reason`・`suggest`)。「避ける同義語」は同じ理由で禁止する異表記である。

| 語 | 品詞 | 定義(禁止の理由) | 対語(置換候補) | 避ける同義語 | 重大度 |
| --- | --- | --- | --- | --- | --- |
| manager | 名詞 | 「管理するもの」以上の意味がなく、無関係な処理が集まる | 責務を表す名詞(Repository, Pool, Registry) | mgr, management | 警告(型名の末尾) |
| helper | 名詞 | 何でも「助け」になり、責務が散らばる | 操作対象の型へメソッドを移す | helpers | 警告 |
| util | 名詞 | 雑多な関数の置き場になる | 機能ごとのモジュール名 | utils, utility, misc | 警告 |
| processor | 名詞 | 何を処理するか語らない | 処理内容を表す名詞(Parser, Validator) | processing | 警告 |
| data | 名詞 | Product と ProductData の違いが分からない雑音語 | 取り除く、または中身を表す語 | — | 警告(末尾) |
| info | 名詞 | data と同じ雑音語 | 取り除く、または中身を表す語 | information | 警告 |
| object | 名詞 | すべてが当てはまり区別にならない | 型の名前そのもの | obj, thing, stuff | 警告 |
| item | 名詞 | 要素であること以外を語らない | 要素の種類を表す名詞 | — | 情報 |
| base | 名詞 | 継承関係を名前に持ち込む | 抽象の意味を表す名詞(Shape) | — | 情報 |
| common | 形容詞 | 雑多な共有物の置き場になる | 機能名 | shared | 警告 |
| temp | 形容詞 | 何の一時値か語らない | 値の意味を表す名詞 | tmp | 警告(ローカル変数は情報) |
| flag | 名詞 | 何が真なのか語らない | isXxx, hasXxx | — | 警告 |
| do | 動詞 | 何をするか語らない | 付録Aの具体的な動詞 | process(動詞として) | 警告 |
| handle | 動詞 | いつ呼ばれるかを示すだけで、何をするか語らない | 処理内容を表す動詞 | on(接頭辞) | 情報 |
| foo | 名詞 | 意味のない仮名 | 意味のある名前 | bar, baz, qux, hoge, fuga, piyo | エラー |
| (連番) | パターン | data1, a2 のような連番は意図を表さない | 違いを表す語 | — | エラー |
| (1文字) | パターン | 意図を表さない | 意味のある名前 | — | 警告(i, j, k, n, x, y は許可) |
| sub | 名詞 | 意味の多い略語(subscriber・subscription・substitute・subtraction など) | 略さない語 | — | 情報(末尾。`sub_tree` のような接頭辞は報告しない) |
| klass | 名詞 | 予約語を避けた綴り換えで紛らわしい | 対象を表す語 | clazz | 情報 |
| str | 接頭辞 | 型を名前に重ねるハンガリアン記法。型は型システムが示す | 取り除く | int, arr, sz, lp, psz | 警告(先頭語) |
| whitelist | 名詞 | 白=良・黒=悪の比喩を持ち込む | allowlist | white-list | 警告(方針次第) |
| blacklist | 名詞 | 同上 | denylist, blocklist | black-list | 警告(方針次第) |
| master | 名詞 | master/slave の比喩 | primary, main | — | 警告(方針次第) |
| slave | 名詞 | 奴隷制の比喩 | replica, secondary, worker | — | 警告(方針次第) |
| sanity | 名詞 | 精神状態を比喩に使う | confidence, coherence | — | 情報(方針次第) |
| dummy | 名詞 | 配慮語とする指針がある | placeholder, stub | — | 情報(方針次第) |

運用上の注意:

- 曖昧語でも設計パターン名として定着したもの(Factory, Repository, EventHandler)や、React の onClick のようなフレームワークの慣習名は、`ignore-words` や `kinds` で外す。
- 業務システムの「マスタ(商品マスタなど)」は master/slave と別義である。禁止は許可より優先するので、domain層に `master` を登録しても禁止は外れない。`ignore-words` に入れるか、`dicts export` で書き出した deny 辞書から master の行を外す。
- 配慮語の置き換えには業界でも賛否がある。採用するかは組織の方針で決める。
- ローマ字の語はこの表ではなく、未知語として検出する。

## 最小構成の決定事項

2026年11月20日に決定。第1段階は Rust のコードだけを対象に、CLIの `check`・`words`・`dicts export` を作る。

| 項目 | 決定 |
| --- | --- |
| 範囲 | 第1段階: CLI の check・words・dicts export。第2段階: LSP(VSCode)、baseline、SARIF、build-dict |
| 対象言語 | 第1段階は Rust のみ(yogolint 自身を検査できる)。第2段階で TypeScript・Python・Java |
| 完成の判定 | 実在するコードベース1つに words を掛け、未知語の数と誤検出の内訳を記録する。2026年11月27日に、分野の違う複数のリポジトリで誤検出率 20% 以下を第1段階を終える基準とした。2026年12月2日に基準を満たし、第1段階を終えた(下記「第1段階の結論」) |
| 辞書・設定の形式 | TOML(保守が終わった serde\_yaml への依存を避ける) |
| 標準辞書 | バイナリに埋め込む。`yogolint dicts export` でファイルに書き出せる(下記) |
| tree-sitter | 本体と tree-sitter-rust の版を固定。同梱の tags.scm が使えるかを最初に確かめる |
| リポジトリ | suzukimitsuru/yogolint、MIT と Apache-2.0 の併用、edition 2024 |
| 構文エラー | ERRORノード内の定義は検査せず、件数だけ報告する |
| 英字以外の識別子 | 検査せず、情報として報告する |
| 照合 | 小文字で照合。原形化は -s / -es / -ies / -ed / -ing と forms のみ。連結語は警告 |
| 終了コード | エラーが1件以上なら1、警告だけなら0 |

標準辞書の埋め込みと書き出し:

- 標準辞書(verbs・nouns・abbrev・deny・english・tech の6層)は `include_str!` でバイナリに埋め込む。辞書ファイルを置かなくても動く。
- `yogolint dicts export [--layer verbs,deny]` で、埋め込み辞書を、参照用の読み取り専用のTOMLファイルとして `.yogolint/dicts/general/` に書き出す。yogolint は読み込まない(0.8.0 で改めた。0.7.0 までは `dicts/` に書き出し、`dictionaries` に指定すれば層ごと差し替えられた)。
- 書き出したファイルの先頭に、yogolint の版と、参照用である旨のコメントを入れる。
- 埋め込み辞書を使わない層は、`builtin-dictionaries` から外す。

## 実装で設計書から変えた点

2026年11月25日、第1段階の実装時に決めた。

| 項目 | 設計書の記述 | 実装 | 理由 |
| --- | --- | --- | --- |
| 避ける同義語の検査位置 | 位置を問わず報告する | 正規の語が動詞・述語接頭辞なら、function種別の先頭語のときだけ報告する。名詞の同義語・略語の展開は位置を問わない | `new_value` の形容詞 new、名詞の store・change・display などまで報告されるため |
| 関数名の先頭に置ける語 | 動詞と is / has / can / should | to(付録Aの表どおり)と from / as / into / with を述語接頭辞(`pos = "prefix"`)として verbs 層に加えた | Rust の変換関数の命名慣習(from_str、as_bytes、into_iter、with_capacity) |
| 禁止語と domain 層 | 「禁止は常に許可より優先」と、付録Bの「domain層に master を登録する」が食い違う | 禁止を優先する。付録Bの注意書きを `ignore-words` か deny 辞書の行を外す運用に改めた | 照合規則の原則を優先した |
| 規則の追加 | deny / avoid / unknown / compound / position | `short`(minWordLength 未満の語、warning)、`non-ascii`(英字以外を含む識別子、info)、`syntax`(構文エラー内の定義の件数、info)を加えた。のちに `short-word`・`non-ascii-identifier`・`syntax-error` に改名した | 付録Bの(1文字)と、決定事項の「英字以外の識別子」「構文エラー」を報告する規則名が無かったため |
| 禁止パターンの照合対象 | 語ごとの判定に含む | 識別子全体(前後の `_` を除き小文字にしたもの)に照合する。識別子の数字が全て辞書に数字込みで登録した語(utf8・u64・rgb8 など)の一部なら照合しない(`StaticAtomicU64`) | 数字は分割で捨てられ、語単位では data1 のような連番を検出できないため |
| 標準の verbs 辞書 | 付録Aの44語 | 対語(unlock・hide・detach・unregister・unsubscribe・pop・receive・revert)を加えた。名詞としても使う語(start・stop・format・set など)は `pos = ["verb", "noun"]` とした | 対語が未知語になり、値の名前の末尾で品詞位置の誤検出が出るため |
| 辞書の品詞 | `pos` は1つ | 文字列か配列のどちらでもよい | 動詞と名詞を兼ねる語のため |
| 連結語の分解 | 語数が最小 | 語数が同じなら語長の二乗和が大きい分け方を採る | savefileas が save / fil / eas に分かれるのを防ぐ |
| 抑止コメント | 語を指定する | 語を省くと、次の行の全ての報告を抑止する | 一時的な抑止を書きやすくするため |
| 終了コード | エラー1件以上で1 | 設定・辞書の誤りは2 | 検査結果と実行失敗を区別するため |
| trait 実装の扱い | 定義箇所を検査する | trait 実装の中のメソッド・関連型・関連定数を抽出しない | 名前は trait 側で決まる参照で、完成判定で誤検出の最大要因(1,320 件)だったため |
| 原形化と禁止・避ける同義語 | 原形化した形で照合する | 語そのものが許可層にあれば、原形化した形で禁止語・避ける同義語を引かない | args → arg(avoid)、string → str(deny)の誤検出(716 件)のため |
| 関数名の先頭語(言語の慣習) | 動詞か述語接頭辞 | 言語ごとに広げる。Rust は名詞・形容詞と先頭語の new を許す | Rust の getter・コンストラクタの慣習(誤検出 361 件)のため。これで自リポジトリの `ignore-words = ["new"]` も不要になった |
| テスト関数 | — | 品詞位置を検査しない | テスト名は文で書くため(誤検出 189 件) |
| 短い語の判定 | 許可層に無く minWordLength 未満の語を報告する | 辞書を引く前に長さで判定する | 冠詞として許可された1文字の `a` が報告されず、品詞の規則で info になっていたため(誤検出 209 件。変数名の `a`、区別の記号の `afd_a`、アルファ値の `luma_a` で、冠詞の用例は無かった)(2026年11月27日) |
| 一般の英単語 | 標準辞書は verbs・nouns・abbrev・deny の4層 | ESDB から生成した english 層と、技術用語の tech 層を加えた。辞書に `[words]` の表(品詞ごとの語の一覧)を書けるようにした | 誤検出の 98% が辞書不足だったため(2026年12月1日) |
| 連結語の分解 | 辞書の語の連結として分解する | english・tech 層の4文字未満の語は部品にしない | english 層の er・sh・uni などで matcher を match / er と分けるのを防ぐ |
| 原形化 | -s / -es / -ies / -ed / -ing | 動作主の名詞 -er / -ers も外す(語幹が4文字以上のとき。matcher → match、parser → parse) | 一般の英語辞書に無い動作主の名詞(matcher・poller・renderer)が多いため |
| 文脈で意味が変わる禁止語 | 禁止は常に許可より優先 | 辞書で `context-word = true` の禁止語は、設定 `[rules.denied-word]` の `context-words` に書いたときだけ禁止する。標準辞書では flag に付けた。辞書は単数形(1語の性質)、設定は複数形(語の一覧)で、同じ語で検索できる | flag は6つのリポジトリで誤検出 107 件、正しい検出 0 件だったため。handle・bar・process は正しい検出の方が多く、master・slave は包摂的な言葉づかいのために禁止するので付けない(2026年12月2日) |
| 型名と同じ名前の値 | 値・定数の名前の末尾語は名詞 | リポジトリの型名の最後の語で終わる値・定数の名前は、名詞として使っているとみなす。CLI は全てのファイルを先に抽出して型名を集め、次に検査する | `notify: Notify` のような名前が、残った誤検出の 81% を占めたため(2026年12月2日) |
| Rust の関数名の先頭語 | 動詞・述語接頭辞・名詞・形容詞 | 品詞を問わない | 副詞・前置詞で始まる getter(`in_bounds`)・コンビネータ(`and_then`)の誤検出のため(2026年12月2日) |
| 数字込みの技術用語 | — | tech 層に Rust の数値型(u64・f32)、色の形式(rgb8・bt709)、命令セット(avx2)などを加えた | 連番の禁止パターンに当たる誤検出のため(2026年12月2日) |
| 製品名・規格名と版の語 | — | tech 層に junit3・ipv6・http2・html5・iso8601・JWT の署名方式(hs256 など)・他の言語の固定長の数値型(int64・uint8)を加えた。html1・json2 のように連番と読める語は加えない | 版が名前の一部の語が、連番の禁止パターンに当たる誤検出のため(2026年12月12日) |
| 版・課題番号の数字 | — | 辞書に `[numbers]` の表を加え、後ろの数字が版(`version`)・課題番号(`issue`)になる語を書けるようにした。語と数字の組は連番とみなさず、名詞として判定する。tech 層には版の語(java・py・python・since・v)を載せた。課題の接頭辞はプロジェクトごとに違うので、標準辞書には載せない | 版や課題番号の名前が連番の禁止パターン・短い語に当たる誤検出のため(2026年12月12日) |
| ドメイン辞書の下書き | — | `yogolint words --format toml` でドメイン辞書の下書きを出す | ドメイン辞書を作る手間を減らすため。未決事項の「ドメイン辞書の初版を作る手順」に当たる |
| 言語の標準の用語 | — | Rust の drop・clone・acquire・release・store・seek・display を、避ける同義語に当たっても許す | 標準辞書の同義語と意味が違うため(誤検出 136 件)。free は Rust 標準の用語でないので、今までどおり報告する(2026年11月27日) |
| 語順の規則 | — | 規則 `function-noun-verb-order` を加えた(関数名が名詞で始まり、後ろに動詞がある) | 名詞で始まる関数名を許すと、`user_delete` のような日本語の語順の名前を見逃すため(2026年11月27日に決定。今後の検討で変わりうる) |
| 値の名前の末尾語 | 名詞 | value種別は前置詞で終わってもよい。to / from / as / into / with の品詞に preposition を加えた | `started_at`、引数の `from` / `to` の慣用名(誤検出 57 件) |
| 真偽値の名前の末尾語 | 値・定数の名前の末尾語は名詞 | is / has / can / should で始まる値・定数は、末尾語の品詞を検査しない | TypeScript の4つのリポジトリで `isActive`・`isOpen` の誤検出が計 289 件あったため。真偽値に is / has を求める方針と食い違っていた(2026年12月5日) |
| 略語 sub | abbrev 層で sub → subtraction | deny 層の禁止語にし、名前の最後の語のときだけ報告する | `subTree`・`subQuery` の接頭辞の sub を略語として報告していたため(TypeScript の3つのリポジトリで計 64 件)。単独の sub も subtraction とは限らない(2026年12月5日) |
| is・has の後ろの動詞 | — | 真偽値の名前でも、is・has の後ろの動詞の原形(分詞でない語)は末尾語の品詞の規則で報告する。verbs 層の open・close・clear に形容詞の品詞を足した | 真偽値の名前の例外で、typeorm の `isTableExist` など英語の誤り 37 件を見逃していたため。open などは `isOpen` の形容詞として使う(2026年12月10日) |
| 規則名 | deny / avoid / unknown / compound / position | 「何を報告するか」を kebab-case の名詞で表す名前に改めた。deny は禁止語(`denied-word`)と禁止パターン(`denied-pattern`)に、position は関数名の先頭語と、型・値・定数の末尾語の4規則に分けた(下の対応表) | 動詞(deny・avoid)や形容詞(unknown・short)だけでは報告の中身を表さず、品詞の規則名に「品詞」が入っていなかったため。分けた規則は別々に重大度を設定できる(2026年11月27日) |
| 規則の設定 | `unknownWord` で未知語の重大度だけを変えられる | `[rules]` で規則ごとの重大度を、品詞の規則では認める品詞(`allow`)も変えられる | 言語の慣習で緩めた規則(名詞で始まる関数名、末尾の前置詞)を、リポジトリの方針で厳しくも緩くもできるようにするため(2026年11月27日) |
| 設定の項目名 | camelCase(`allowCompoundWords`。cspell の設定名に合わせていた) | kebab-case(`allow-compound-words`) | `[rules]` の規則名(kebab-case)と1つのファイルで混ざるため。`yogolint.toml` は cspell に読まれないので、cspell に合わせる利点が無い。未公開のうちに書き方を改めた(2026年11月27日) |

## 第1段階の完成判定

この節と次の節の規則名は、計測したときの名前(deny・avoid・unknown・compound・position・short)で記す。今の名前との対応:

| 計測時 | 今 |
| --- | --- |
| deny | denied-word、denied-pattern(連番など) |
| avoid | avoided-word |
| unknown | unknown-word |
| compound | compound-word |
| position | function-first-word-part-of-speech、type- / value- / constant-last-word-part-of-speech |
| short | short-word |
| word-order | function-noun-verb-order |

2026年11月26日に実施。「実在するコードベース1つに words を掛け、未知語の数と誤検出の内訳を記録する」の結果を記す。

### 対象と条件

| 項目 | 内容 |
| --- | --- |
| 対象 | [ripgrep](https://github.com/BurntSushi/ripgrep) 16.0.0(コミット 669cb4c)。`.rs` 105 ファイル、58,485 行 |
| 抽出した定義 | 10,148 件(function 3,034、type 435、value 6,322、constant 357)。うち trait 実装のメソッド 1,025 件、`#[test]` 関数 552 件 |
| 設定 | 既定値(`yogolint.toml` なし)。標準辞書の4層だけを使い、ドメイン辞書は置かない |
| コマンド | `yogolint check --format json`、`yogolint words --format json`(release ビルド) |
| 所要時間 | 約 0.5 秒(Apple Silicon の MacBook、単一スレッド) |

実施中に、数字込みの辞書語(`utf8` など)で終わる識別子で分割処理が範囲外を読んで落ちる不具合が見つかった。これを直してから計測した(`split.rs`、回帰テストを追加)。

### 結果

報告は 8,985 件(エラー 78、警告 7,212、情報 1,695)。

| 規則 | 件数 |
| --- | --- |
| unknown | 5,663 |
| avoid | 1,678(info 1,538、warning 140) |
| position | 829(warning 688、info 141) |
| short | 478 |
| deny | 193(error 78、warning 99、info 16) |
| compound | 144 |

**未知語は 743 語、出現 5,663 回。** trait 実装のメソッド名に出るものを除くと 733 語・4,983 回で、内訳は次のとおり。

| 区分 | 語数 | 出現数 | 例 |
| --- | --- | --- | --- |
| 辞書不足(英単語) | 469 | 3,329 | matcher, printer, haystack, expected, searcher, binary, separator |
| 辞書不足(技術用語・固有名詞・機能語) | 117 | 712 | glob, stdin, stdout, symlink, gitignore, unicode, mmap, it, if |
| 正しい検出(略語・略語の連結・誤字) | 147 | 942 | rdr, wtr, td, ig, pat, linebuf, bufwtr, uft(utf の誤字) |

### 誤検出の内訳

全 8,985 件を1件ずつ次の区分に分けた。**正しい検出は 2,161 件(24%)、誤検出は 6,824 件(76%)。**

| 区分 | 件数 | 主な原因(件数) |
| --- | --- | --- |
| 辞書不足 | 4,056 | 一般的な英単語 3,329、技術用語・固有名詞・機能語 712、数字込みの技術用語(PCRE2, sse2, avx2, u64)が連番パターンに当たる 15 |
| 規則の誤り | 1,368 | 原形化で args → arg が avoid に当たる 705、Rust の getter・コンストラクタ名の先頭が名詞 261、テスト関数名の先頭が動詞でない 189、Rust のコンストラクタ new 100、前置詞で終わる慣用名(started_at、from / to)57、CLI のフラグ(flag)を禁止 37、原形化で string → str が禁止語に当たる 10、1文字の a が冠詞として許可され short にならない 6、連番パターンが issue 番号(regression_106)に当たる 2、lens → len 1 |
| 抽出誤り | 1,320 | trait 実装のメソッド名(fmt, next, from_str など)。名前は trait 側で決まり、実装側は参照に当たる |
| 分割誤り | 80 | 辞書に無い英単語を連結語として分解した(terminator → term / in / at / or、append、stepper、nothing、overflow) |
| (正しい検出) | 2,161 | 略語・略語の連結・誤字 942、避ける同義語・略語の展開(err, dir, buf, len)478、1文字の名前 478、禁止語・連番(ig0, index1, whitelist, data)124、末尾が名詞でない 78、連結語(filesize, hostname, lineno)61 |

分類の方法:

- 未知語は macOS の英語辞書(`/usr/share/dict/words`)に原形が載るかで英単語かを判定し、略語(pat, caps, iter など)は目視で正しい検出へ移した。
- trait 実装のメソッドと `#[test]` 関数は、tree-sitter で構文木を辿って判定した。
- 「正しい検出」は設計書の方針どおりの報告を指す。err・buf・len や1文字の名前は Rust では慣用だが、方針どおりなので正しい検出に数えた。
- 大小文字・区切り文字・数字による分割の誤りは見つからなかった。分割誤りはすべて連結語の分解による。

### 判定と改善の優先順位

第1段階の機能は全て動き、58,000 行を 0.5 秒で検査できた。一方で**誤検出が 76% あり、このままでは実用にならない。** 第2段階へ進む前に、次の改善を行う。

| 順 | 改善 | 減る誤検出 |
| --- | --- | --- |
| 1(済) | trait 実装(`impl Trait for X`)のメソッドを抽出から外す。外部の名前は対象外とする方針に合う | 1,320 |
| 2(済) | 原形化の修正。語そのものが許可層にあれば、原形化した形で avoid・deny を引かない | 716 |
| 3(済) | 言語ごとの品詞規則。Rust では名詞で始まる関数名(getter・コンストラクタ)と `new` を許し、テスト関数は品詞位置の検査から外す | 550 |
| 4 | 標準辞書を広げる。一般的な英単語、技術用語(stdin, glob, symlink, unicode)、数字込みの語(pcre2, sse2, avx2, u64, utf16)を足す。一般の英単語は連結語として分解しない | 4,136 の大部分 |
| 5 | 前置詞で終わる慣用名(_at、from / to)の扱いと、1文字の冠詞 a を short にすることを決める。前置詞は value の名前の末尾で許すことにした(2026年11月27日に実施) | 63 |

1〜3 は規則と抽出の直しで済み、合わせて約 2,600 件(誤検出の 38%)が減る見込み(2026年11月27日に実施。結果は次の「改善1〜3の後の再計測」)。4 は辞書の量の問題で、どこまで標準辞書に持たせ、どこからドメイン辞書に任せるかを決める必要がある。flag のような文脈で意味が変わる禁止語(37 件)は、ドメイン辞書で禁止を外せるようにするか(付録B の master と同じ問題)と合わせて決める。

### 改善1〜3の後の再計測

2026年11月27日、改善1〜3を入れて同じ条件で計測し直し、同じ基準で分類した。

| 項目 | 改善前 | 改善後 |
| --- | --- | --- |
| 抽出した定義 | 10,148 | 9,085(trait 実装のメソッド 1,025 件と関連型・関連定数 38 件を外した) |
| 報告 | 8,985 | 6,397 |
| 未知語 | 743 語・5,663 回 | 735 語・4,980 回 |
| 正しい検出 | 2,161(24%) | 2,154(34%) |
| 誤検出 | 6,824(76%) | 4,243(66%) |
| 辞書不足 | 4,056 | 4,050 |
| 規則の誤り | 1,368 | 113 |
| 抽出誤り | 1,320 | 0 |
| 分割誤り | 80 | 80 |
| 所要時間 | 約 0.5 秒 | 約 0.5 秒 |

残った規則の誤り 113 件の内訳:

| 原因 | 件数 | 対応 |
| --- | --- | --- |
| 前置詞で終わる慣用名(started_at、from / to) | 57 | 改善5 |
| CLI のフラグ(flag)を禁止 | 37 | 文脈で意味が変わる禁止語の扱い(付録Bの master と同じ問題) |
| 副詞・前置詞・接続詞で始まる getter・コンビネータ名(only_matching、per_match、and_then、or) | 10 | getter はフィールド名と同じなので、Rust では先頭語の品詞を問わないかを検討する |
| 1文字の a が冠詞として許可され short にならない | 6 | 改善5 |
| 連番パターンが issue 番号(regression_106)に当たる | 2 | 数字の前に `_` がある名前をパターンから外すかを検討する |
| 原形化で lens → len が avoid に当たる | 1 | 辞書不足(lens を英単語として足せば消える) |

注:

- 改善前の分類では、trait 実装の関連型(`type Err`・`type Item`)の報告を「正しい検出」に数えていた(約 10 件)。改善後はこれらを抽出しないので、正しい検出が 2,161 件から 2,154 件に減った。
- 誤検出の 95%(4,050 件)は辞書不足になった。残りの改善は辞書の方針(改善4)が中心になる。

### 分野の違う複数のリポジトリでの計測

2026年11月27日、ripgrep だけでは偏りがあるため、分野の違う3つのリポジトリを加えて計測した。語順の規則と、値の名前の末尾の前置詞の許可を入れた版で測った。第1段階を終える基準は、**誤検出率 20% 以下**とする(暫定)。

| リポジトリ | 分野 | 版(コミット) | `.rs` ファイル | 行 | 所要時間 |
| --- | --- | --- | --- | --- | --- |
| [ripgrep](https://github.com/BurntSushi/ripgrep) | CLI の検索ツール | 16.0.0(669cb4c) | 105 | 58,485 | 0.56 秒 |
| [tokio](https://github.com/tokio-rs/tokio) | 非同期実行基盤・ネットワーク | tokio-1.54.1(b53b2001) | 811 | 188,485 | 0.99 秒 |
| [alacritty](https://github.com/alacritty/alacritty) | GUI の端末エミュレータ | v0.17.0(94e7c88) | 88 | 33,696 | 0.18 秒 |
| [image](https://github.com/image-rs/image) | 画像の符号化・復号 | v0.25.10(76e57184) | 114 | 39,544 | 0.22 秒 |

条件は第1段階の完成判定と同じ(既定の設定、標準辞書の4層だけ、release ビルド、Apple Silicon の MacBook)。

| 区分 | ripgrep | tokio | alacritty | image | 合計 |
| --- | --- | --- | --- | --- | --- |
| 報告 | 6,322 | 26,047 | 5,097 | 7,315 | 44,781 |
| 正しい検出 | 2,114 | 9,630 | 1,085 | 2,562 | 15,391 |
| 辞書不足 | 4,070 | 15,913 | 3,847 | 4,631 | 28,461 |
| 規則の誤り | 58 | 331 | 58 | 90 | 537 |
| 分割誤り | 80 | 173 | 107 | 32 | 392 |
| 抽出誤り | 0 | 0 | 0 | 0 | 0 |
| **誤検出率** | **67%** | **63%** | **79%** | **65%** | **66%** |
| 辞書不足を除いた誤検出率 | 6% | 5% | 13% | 5% | — |

未知語:

| リポジトリ | 未知語 | 出現 |
| --- | --- | --- |
| ripgrep | 735 語 | 4,980 回 |
| tokio | 1,376 語 | 19,913 回 |
| alacritty | 794 語 | 4,194 回 |
| image | 910 語 | 5,424 回 |
| 4つを合わせて | 2,788 語 | 34,511 回 |

| 出るリポジトリの数 | 語数 | 出現 | 例 |
| --- | --- | --- | --- |
| 4つ全て | 67 | 4,712 | inner, try, panic, expected, block, reader, writer, after, before, decoder, now, zero |
| 3つ | 182 | 6,534 | |
| 2つ | 462 | 9,926 | |
| 1つだけ | 2,077 | 13,339 | |

規則の誤りの内訳(4つの合計):

| 原因 | 件数 | 主な出どころ |
| --- | --- | --- |
| 1文字の a が冠詞として許可され short にならない | 209 | tokio 131、image 65 |
| 文脈で意味が変わる禁止語(CLI・OS のフラグの flag / flags、端末の master、UI の bar、tokio の Handle) | 138 | 全て |
| Rust 標準の用語が避ける同義語に当たる(drop → remove、clone → copy、acquire → lock、release → dispose、seek、store) | 140 | tokio 129 |
| 副詞・前置詞で始まる getter・コンビネータ名(in_bounds、no_limits、and_then、for_each) | 37 | 全て |
| 連番パターンが意味のある数字に当たる(SelectTab1〜9、regression_106) | 12 | alacritty 9 |
| 原形化で lens → len が avoid に当たる | 1 | ripgrep |

語順の規則(`function-noun-verb-order`。計測時の名前は `word-order`)の報告は tokio の 6 件だけで、全て名詞＋動詞の語順だった(`task_remove`、`task_push_back`、`service_write` など)。うち `env_remove`・`env_clear` は標準ライブラリの `std::process::Command` に名前を合わせたもの。計測中に、`to` の後ろの動詞(`worker_to_notify`)を報告する誤りが見つかったので直した。

分類の方法:

- 第1段階の完成判定と同じ基準で、スクリプトで分けた。未知語は、目視で選んだ略語の一覧に当たれば正しい検出、それ以外は辞書不足とした。英単語かどうかは macOS の英語辞書で判定した。
- 値の名前の末尾が、同じリポジトリの型名の最後の語と同じなら(tokio の `notify: Notify`、`ready: Ready`)、その分野の名詞として使っているとみなし、辞書不足に数えた。ripgrep の値は再分類したので、改善1〜3の後の再計測の値と少し違う。
- 避ける同義語・1文字の名前・連番は、設計書の方針どおりなので正しい検出に数えた。

判定:

- 4つとも**誤検出率は 63〜79% で、基準の 20% に届かない。** 誤検出の 97% は辞書不足で、辞書不足を除くと 5〜13% になる。基準を満たせるかは、標準辞書を広げる改善4で決まる。
- 2つ以上のリポジトリに出る未知語は 711 語で、未知語の出現の 61% に当たる。標準辞書に足す語の候補になる。1つのリポジトリだけに出る 2,077 語(出現の 39%)は、ドメイン辞書に任せる候補になる。
- alacritty は、辞書不足を除いても 13% と高い。英単語を連結語として分解する誤り(viewport、inline、underline)が多いため。

### 冠詞の a と Rust 標準の用語の直しの後の再計測

2026年11月27日、短い語を辞書より先に長さで判定し、Rust 標準の用語7語を許す直しを入れて、同じ4つのリポジトリで計測し直した。分類の基準は前節と同じ。ただし free は Rust 標準の用語でないので、前節では規則の誤りに数えた 4 件を正しい検出に数えた。

| 区分 | ripgrep | tokio | alacritty | image | 合計 |
| --- | --- | --- | --- | --- | --- |
| 報告 | 6,319 | 25,658 | 5,027 | 7,316 | 44,320 |
| 正しい検出 | 2,121 | 9,843 | 1,094 | 2,644 | 15,702 |
| 辞書不足 | 4,068 | 15,571 | 3,780 | 4,619 | 28,038 |
| 規則の誤り | 50 | 71 | 46 | 21 | 188 |
| 分割誤り | 80 | 173 | 107 | 32 | 392 |
| **誤検出率** | **66%** | **62%** | **78%** | **64%** | **65%** |
| 辞書不足を除いた誤検出率 | 6% | 2% | 12% | 2% | — |
| 所要時間 | 0.24 秒 | 0.84 秒 | 0.17 秒 | 0.20 秒 | — |

- 規則の誤りは 537 件から 188 件に減った。冠詞の `a`(209 件)と Rust 標準の用語(136 件)は 0 件になった。
- 冠詞の `a` の 209 件は `short-word`(warning)になり、正しい検出に数えた。
- Rust 標準の用語の変化形(dropped、stored など)が未知語でなくなり、未知語の出現が tokio で 411 回、alacritty で 67 回減った。
- 残った規則の誤りは、文脈で意味が変わる禁止語(flag・master・bar・handle、138 件)、副詞・前置詞で始まる getter(37 件)、意味のある数字に当たる連番(12 件)、原形化で lens → len が avoid に当たる(1 件)。
- 誤検出率は 62〜78% のままで、基準の 20% に届くかは引き続き改善4(標準辞書を広げる)で決まる。

### 一般の英単語と技術用語を加えた後の計測

2026年12月1日、english 層と tech 層を加え、測り方を改めて計測した。

測り方の変更(2026年12月1日に決定):

- 誤検出率は、標準辞書と、そのリポジトリのドメイン辞書を使って測る。ドメイン辞書は `yogolint words --format toml` の下書きから略語・誤字の行を消したもので、200 語までとする。比較のため、標準辞書だけの誤検出率も記録する。
- tech 層の語は4つのリポジトリから選んだので、辞書づくりに使わないリポジトリを2つ加えた(axum・rodio)。
- 分類の基準は前節と同じ。ただし略語の一覧を見直し、ret・sig・mult・iters などを略語に加えた(前節までは辞書不足に数えていた)。

| リポジトリ | 分野 | 版(コミット) | `.rs` ファイル | 行 |
| --- | --- | --- | --- | --- |
| [axum](https://github.com/tokio-rs/axum) | Web フレームワーク | axum-v0.8.9(c59208c) | 296 | 43,653 |
| [rodio](https://github.com/RustAudio/rodio) | 音声の再生 | v0.23.0(c93a661) | 108 | 18,785 |

| 誤検出率 | ripgrep | tokio | alacritty | image | axum(辞書づくりに不使用) | rodio(辞書づくりに不使用) |
| --- | --- | --- | --- | --- | --- | --- |
| 前節(標準辞書だけ) | 66% | 62% | 78% | 64% | — | — |
| 標準辞書だけ | 15% | 17% | 23% | 25% | 13% | 16% |
| **標準辞書＋ドメイン辞書** | **7%** | **11%** | **7%** | **6%** | **9%** | **6%** |
| ドメイン辞書の語数 | 82 | 147 | 94 | 142 | 32 | 27 |
| 所要時間 | 0.28 秒 | 0.88 秒 | 0.20 秒 | 0.24 秒 | 0.26 秒 | 0.14 秒 |

標準辞書＋ドメイン辞書で残った誤検出の内訳:

| 原因 | ripgrep | tokio | alacritty | image | axum | rodio |
| --- | --- | --- | --- | --- | --- | --- |
| 型名と同じ名前の値(`notify: Notify`) | 97 | 1,193 | 34 | 57 | 144 | 36 |
| 文脈で意味が変わる禁止語(flag・master・bar・handle) | 37 | 52 | 37 | 12 | 2 | 0 |
| 副詞・前置詞で始まる getter(in_bounds・and_then) | 26 | 33 | 0 | 8 | 13 | 1 |
| 数字込みの技術用語が連番に当たる(rgb8・u64) | 15 | 14 | 12 | 87 | 3 | 4 |
| 意味のある数字に当たる連番、原形化の誤り | 3 | 0 | 9 | 1 | 1 | 0 |

判定:

- **標準辞書＋ドメイン辞書で、6つのリポジトリ全てが基準(誤検出率 20% 以下)を満たした。** 辞書づくりに使わない axum・rodio も 9%・6% で、tech 層を選んだリポジトリに合わせただけの結果ではない。
- ドメイン辞書は 27〜147 語で、上限の 200 語に届かなかった。
- 標準辞書だけでは、alacritty(23%)と image(25%)が基準を超える。残りは各分野の用語(端末の pty・ipc、画像の rgba・exif)で、ドメイン辞書に任せる範囲である。
- 残った誤検出で最も多いのは、型名と同じ名前の値(tokio で 1,193 件)。リポジトリの型名を名詞とみなせば、さらに減る。
- ドメイン辞書に連結語(filesize など)が入るので、正しい検出が少し減る(ripgrep で 64 件)。下書きから連結語の行も消せば防げる。

### 残った誤検出の対策の後の計測

2026年12月2日、型名と同じ名前の値、数字込みの技術用語、Rust の関数名の先頭語、文脈で意味が変わる禁止語(flag)の4つを直して、同じ6つのリポジトリで計測し直した。測り方は前節と同じ。分類では、型名と同じ名前とみなすのを値・定数の名前だけにした(規則と揃えた)。

| 誤検出率 | ripgrep | tokio | alacritty | image | axum | rodio |
| --- | --- | --- | --- | --- | --- | --- |
| 前節(標準辞書＋ドメイン辞書) | 7% | 11% | 7% | 6% | 9% | 6% |
| 標準辞書だけ | 9% | 8% | 19% | 22% | 5% | 11% |
| **標準辞書＋ドメイン辞書** | **0.2%** | **0.9%** | **2%** | **1%** | **0.7%** | **0.7%** |
| ドメイン辞書の語数 | 82 | 147 | 93 | 142 | 32 | 27 |
| 所要時間 | 0.28 秒 | 0.87 秒 | 0.21 秒 | 0.23 秒 | 0.26 秒 | 0.14 秒 |

標準辞書＋ドメイン辞書で残った誤検出(6つで計 186 件):

| 原因 | 件数 | 対応 |
| --- | --- | --- |
| 禁止語の文脈による誤検出(端末の master、UI の bar、tokio の Handle) | 33 | 正しい検出の方が多い語、または包摂的な言葉づかいの語なので、抑止コメントか `ignore-words` で外す |
| 型名と同じ名前の値(他のクレートの型名。tokio の Next など) | 85 | 型名はリポジトリの中の定義だけから集めるため |
| 数字に意味がある名前が連番に当たる(rotate90、BMP の V5、色の規格 Smpte2084、画素の深さ Rgb4) | 54 | 下の行と同じ課題として残す。分類は目安で、f1・l1 のような連番も一部含む |
| 意味のある数字が連番に当たる(SelectTab1・regression_106) | 13 | 課題として残す。チケット番号など意味のある番号かを判断できるか、検討してから決める |
| 原形化で lens → len が avoid に当たる | 1 | — |

所要時間は、全てのファイルを抽出してから検査するようにしても変わらなかった。

### 第1段階の結論

2026年12月2日、第1段階を終えた。

- **基準を満たした。** 標準辞書＋ドメイン辞書で、分野の違う6つのリポジトリ(ripgrep・tokio・alacritty・image・axum・rodio)の誤検出率は 0.2〜2% で、基準の 20% 以下だった。辞書づくりに使わなかった axum・rodio も 0.7%。
- 標準辞書だけでは 5〜22%。alacritty(19%)と image(22%)は、各分野の用語をドメイン辞書に入れて基準を満たす。ドメイン辞書は `yogolint words --format toml` の下書きから作り、27〜147 語だった。
- 58,000 行(ripgrep)を約 0.3 秒、188,000 行(tokio)を約 0.9 秒で検査できる。

課題として残したもの(第2段階以降で扱う):

| 課題 | 件数(6つの合計) | 方針 |
| --- | --- | --- |
| 意味のある数字が連番に当たる(SelectTab1・regression_106・rotate90・Smpte2084) | 67 | チケット番号など意味のある番号かを判断できるかを検討してから決める |
| 他のクレートの型名と同じ名前の値(tokio の Next) | 85 | 型名をリポジトリの中の定義からしか集めないため。依存クレートの型名を使うには型情報が要る |
| 禁止語の文脈による誤検出(端末の master、UI の bar、tokio の Handle) | 33 | 抑止コメントか `ignore-words` で外す |
| 一般の英単語を略語として登録した語の展開先(caps は captures か capacity か) | — | 展開先を1つしか示せない |

公開: 第1段階を終えた版を 0.1.0 として crates.io に公開した(2026年12月2日)。同じ日に、実行ファイルの配布(GitHub Releases)も始めた。

- 実行ファイル: Linux(x86_64・aarch64、glibc 2.35 以上)と macOS(Apple Silicon・Intel)。Windows(x86_64・aarch64)は第2段階の 0.2.0 から
- 第2段階の版: 0.2.0(Windows 対応、2026年12月2日)、0.3.0(baseline・`--diff`・SARIF、2026年12月3日)、0.4.0(言語サーバーと VSCode 拡張、2026年12月3日)、0.5.0(TypeScript、2026年12月10日)、0.6.0(Python、2026年12月11日)、0.7.0(Java、2026年12月12日)
- 手順: `v` で始まるタグを push すると、`.github/workflows/release.yml` が次の2つを並行して行う。説明は CHANGELOG.md のその版の節
  - crates.io への公開。載せるのはソースなので、実行ファイルのビルドを待たない
  - 実行ファイルのビルドと GitHub Release の作成。ビルドが一つでも失敗するか取り消されたら、GitHub Release を作らない(v0.2.0 で、実行機が割り当てられず取り消されたビルドの実行ファイルが欠けた GitHub Release ができたため。2026年12月2日)
- crates.io への公開は Trusted Publishing(GitHub Actions の OIDC)で行い、API トークンを置かない
- 実行機が割り当てられずに取り消されたジョブは、`.github/workflows/rerun-unassigned.yml` が自動で再実行する。GitHub の macOS arm64 の実行機は混んでいて、約 15 分割り当てられないとジョブが取り消される。再実行するのは、失敗・取り消しのジョブが全て「実行機の名前が空・手順が 0 個・注釈に not acquired by Runner」のときだけで、最初の実行と合わせて3回まで。同じブランチ・タグに番号の大きい実行があれば再実行しない(2026年12月2日)。最新の実行の問い合わせが空を返したときは、新しい実行は無いとみなす(Actions の中で、実行があるのに空が返り、再実行が止まったため。2026年12月3日)

## 第2段階の計画

2026年12月2日に決定。区切りごとに版を上げて公開する。

| 順 | 内容 | 版 | 状態 |
| --- | --- | --- | --- |
| 1 | Windows 対応(CI と実行ファイルに Windows を加え、パスの区切りと改行を扱う) | 0.2.0 | 公開(2026年12月2日) |
| 2 | baseline と `--diff`(今ある違反を記録し、新しい違反・変更した定義だけを報告する) | 0.3.0 | 公開(2026年12月3日) |
| 3 | SARIF 出力(GitHub のコードスキャンに載せる) | 0.3.0 | 公開(2026年12月3日) |
| 4 | 言語サーバー(`yogolint lsp`)と VSCode 拡張 | 0.4.0 | 公開(2026年12月3日) |
| 5 | TypeScript・Python・Java(1言語ずつ) | 0.5.0〜 | TypeScript を公開(0.5.0、2026年12月10日)。Python を公開(0.6.0、2026年12月11日)。Java を公開(0.7.0、2026年12月12日) |
| 6 | build-dict(cspell 用の .txt) | 随時 | 未着手。「## 正式版(1.0.0)までの計画」の C2 |
| 7 | 第1段階で残った課題(意味のある数字・他のクレートの型名・略語の展開先) | 随時 | 意味のある数字のうち、製品名・規格名の語と、版・課題番号のカテゴリを作った(2026年12月12日、0.8.0。下の「数字が入る名前」)。他のクレートの型名・略語の展開先は未着手(「## 正式版(1.0.0)までの計画」の C4・C3) |

決めたこと:

- 言語サーバーの部品は `lsp-server`(rust-analyzer が使う同期型)。tokio が要らず、同期型の中核をそのまま呼べる
- VSCode 拡張は、プラットフォーム別の VSIX に実行ファイルを同梱する。Marketplace・Open VSX の発行者の登録と初回の公開は、リポジトリの持ち主が行う
- 新しい言語を終える判定は第1段階と同じ。分野の違う2つのリポジトリで、標準辞書＋200 語以下のドメイン辞書の誤検出率が 20% 以下
- baseline は行番号ではなく「ファイル・識別子・規則」の組で記録する。編集で行がずれても外れない

### Windows 対応

- 報告のパスは、OS によらず区切りを `/` にそろえる(text・JSON。baseline・SARIF も同じにする)
- 改行が CRLF のソースでも、行・列と抑止コメントは LF と同じに働く
- リポジトリの改行は `.gitattributes` で LF にそろえる。Windows で取り出しても、埋め込みの辞書とテストの期待値が変わらない
- CI のテストに windows-latest を加え、実行ファイルは x86_64・aarch64 の zip を作る

### baseline と --diff

2026年12月2日に作った(0.3.0)。

- `yogolint baseline` は、設定の対象を全て検査し、重大度 none 以外の報告をベースラインのファイルに書く。ファイルは `.yogolint/baseline.json`(0.7.0 までは `.yogolint-baseline.json`)。リポジトリにコミットして共有する
- 記録は行番号ではなく「ファイル・識別子・規則・語」の組と、その件数。編集で行がずれても外れない。関数ごとの同名の変数のように同じ組が何度も出るので件数を持ち、記録より多く出た分は報告する
- `yogolint check` は、ベースラインのファイルがあれば、記録した報告を除く。終了コードも、除いた後の報告で決める。除いた件数は要約の `baselined` に、記録にあるがもう報告されない件数は `stale_baseline` に出す(検査したファイルの分だけ数える)。もう報告されない件数があれば、`yogolint baseline` で記録し直すよう知らせる
- `--diff <ref>` は、参照と HEAD の分岐点(`git merge-base`)から変えた行にある定義だけを報告する。コミットしていない変更と、git が追跡していない新しいファイルも含む。型名を集める1回目は全てのファイルで行う(値の名前が型名で終わるかの判定のため)
- baseline と `--diff` は一緒に使える。CI では、ベースラインで既存の違反を除き、`--diff origin/main` で変えた定義だけを見る
- ベースラインのファイルの形式:

  ```json
  {
    "version": 1,
    "findings": [
      { "path": "src/order.rs", "identifier": "OrderMgr", "rule": "denied-word", "word": "mgr", "count": 1 }
    ]
  }
  ```

### SARIF 出力

2026年12月3日に作った(0.3.0)。

- `yogolint check --format sarif` は SARIF 2.1.0 を標準出力に出す。要約(件数・ベースラインの知らせ)は text と同じく標準エラーに出し、終了コードも text と同じ。ベースラインと `--diff` も同じに効く
- 規則は13個全てを `tool.driver.rules` に並べ、報告は `ruleId` と `ruleIndex` で指す。規則の説明(`shortDescription`)は README の規則の表と同じ文で、`helpUri` は README の「規則」の節。既定の重大度(`defaultConfiguration.level`)は、辞書の項目ごとに重大度を持つ規則(denied-word・denied-pattern・avoided-word)には書かない
- 重大度は error → `error`、warning → `warning`、info → `note`
- 位置は語の範囲(`startLine`・`startColumn`・`endColumn`)。列は文字単位なので、`columnKind` を `unicodeCodePoints` にする。終わりの列を出すため、中核の `Location` に `end_column` を足した(JSON にも出る)
- パスは、相対パスなら `uriBaseId` を `%SRCROOT%` とした相対 URI、絶対パスなら file URI。区切りは `/`、URI に使えない文字は `%XX` にする。GitHub は相対パスをリポジトリの根から解決するので、リポジトリの根で実行する
- 報告の文は「識別子: 文」とし、禁止語・禁止パターンは text と同じく候補を添える。識別子・語・置換候補は `properties` にも入れる
- `partialFingerprints` は出さない。GitHub の `upload-sarif` が行の内容から作る

### 言語サーバー

2026年12月3日に作った(0.4.0)。上の「VSCode連携」の設計に沿う。

- `yogolint lsp` は、標準入出力で LSP を話す。部品は `lsp-server` と `lsp-types`
- 文書の内容はエディタから全体を受け取り(`textDocumentSync` の change は Full)、保存前の内容を検査する。開いたときはすぐ、変えたときは 300ms まとめてから検査する。閉じたら報告を消す
- 設定・辞書・ベースラインは、ワークスペースのフォルダごとに、フォルダから親をたどって見つけた `yogolint.toml` と `.yogolint/` を読む(無ければ既定値)。`--config` を指定すれば、それだけを使う。文書は、それを含む最も深いフォルダの設定で検査する。どのフォルダにも入らない文書は検査しない
- 対象のファイルは CLI と同じに決める(言語・`include`・`exclude`)。対象外の文書には空の報告を送る
- 型名は、設定を読んだときにフォルダの対象ファイルの全てから集める(CLI の1回目と同じ)。開いた文書の型名も、検査のたびに加える。消した型名は、読み直すまで残る
- 設定・ドメイン辞書・ベースラインのファイルの変更は、クライアントに `client/registerCapability` で監視を頼む(クライアントが動的な登録に対応するときだけ)。`workspace/didChangeWatchedFiles` を受けたら、全てのフォルダを読み直し、開いている全文書を検査し直す
- 設定が読めなければ `window/showMessage` で知らせ、そのフォルダの文書は報告しない。直して保存すれば読み直す
- ワークスペースのフォルダを加えたり外したりしたら(`workspace/didChangeWorkspaceFolders`)、その分の設定・辞書を読み、開いている文書を検査し直す。監視も頼み直す(0.9.0 から)
- ベースラインに記録した報告は、重大度によらず Information とし、文に「(ベースラインに記録済み)」を添える
- 位置は UTF-16 の単位(LSP の既定)。中核のバイト位置から、行の頭からの UTF-16 の単位の数に直す
- Diagnostic の `code` は規則名、`codeDescription` は README の「規則」の節、`source` は `yogolint`。文は CLI の text と同じ(禁止語・禁止パターンには候補を添える)
- CLI と共有するため、設定・辞書を読む部分を `workspace.rs` に、対象ファイルの判定を `files.rs` の `Filter` に分けた

### VSCode 拡張

2026年12月3日に作った(0.4.0)。`editors/vscode` に置く。

- `vscode-languageclient` で `yogolint lsp` を起動する薄いクライアント(0.9.0 から、コマンドも持つ。「B1〜B5」の節)。対象の文書は `file` の Rust・TypeScript・TypeScript React(言語を足したら `documentSelector` と `activationEvents` にも足す)。それらの文書を開くか、ワークスペースに `yogolint.toml` があれば動く
- 設定は `yogolint.enable`(既定 true)と `yogolint.path`(既定は空)の2つだけ。変えたら言語サーバーを起動し直す。実行ファイルは、`yogolint.path`、拡張に同梱の `server/yogolint`、PATH の `yogolint` の順に探す
- 拡張は esbuild で `dist/extension.js` の1ファイルにまとめ、VSIX には `node_modules` を入れない
- アイコンは、名前そのもの(ローマ字の yōgo。本ツールが検出する悪い命名の例)に、エディタの警告の波線を引いた絵(2026年12月3日に決定)。元は `images/icon.svg` で、字は Menlo Bold を輪郭にしてフォントに依らない。Marketplace は SVG のアイコンを受け付けないので、256px の `images/icon.png` に書き出して使う
- 配り方: リリースの build ジョブで、各プラットフォームの実行ファイルを同梱した VSIX(`--target` が linux-x64・linux-arm64・darwin-arm64・darwin-x64・win32-x64・win32-arm64)を作り、GitHub Release に添付する。拡張の版は `editors/vscode/package.json` に書き、タグと合わなければリリースを止める(版を上げるときは Cargo.toml と一緒に上げる)
- 公開先は、今のところ Visual Studio Marketplace だけにする(2026年12月3日に決定)。Open VSX(VSCodium・Cursor などが使う)には公開しない。publisher は `suzukimitsuru`(リポジトリの持ち主の他の拡張と同じ)
- Marketplace への公開は `.github/workflows/marketplace.yml` が Trusted Publishing(GitHub Actions の OIDC、`vsce publish --oidc`)で行う。秘密情報は置かない。タグの push で動いた Release が成功したら、そのタグの GitHub Release の VSIX 6 個をチェックサムを確かめてから公開する。`--skip-duplicate` を付けるので、途中で失敗しても再実行すれば残りを公開する
- Marketplace の publisher のポリシーは、リポジトリ `suzukimitsuru/yogolint`・ワークフロー `marketplace.yml`・環境 `marketplace` を指定している。ファイル名や環境名を変えたら、ポリシーも作り直す
- 手動実行で `check` を選ぶと、トークンの交換だけを試して公開しない(設定の確認用。最初の交換でポリシーが恒久的に有効になる)。タグを指定すれば、そのタグの VSIX を公開し直せる
- 0.4.0 で初めて公開した(2026年12月3日)。まだ Marketplace に無い拡張の最初の版も、`--oidc` で作れた(文書には書いていなかった)。管理ページから VSIX を上げる手間は要らなかった。6 プラットフォームの VSIX を全て公開した
- 0.5.0(2026年12月10日)では、ワークフローが公開を終えた(15:12 UTC)後もしばらく、版の一覧の問い合わせと拡張のページが 0.4.0 を返した。その間も、版を指定すれば 0.5.0 の VSIX を取得できた。後で問い合わせると 0.5.0 が載り、最終更新は 15:20 UTC だった
- 0.6.0(2026年12月11日)でも同じだった。ワークフローが公開を終えた(22:37 UTC)後、版の一覧は 0.5.0 を返し、22:43 UTC に 0.6.0 が載った(最終更新 22:43 UTC)。Release のワークフローは再実行なしで終わった(x86_64-apple-darwin のビルドは実行機を5分待った)
- 0.7.0(2026年12月12日)でも同じだった。ワークフローが公開を終えた(00:07 UTC)後、版の一覧は 0.6.0 を返し、00:14 UTC に 0.7.0 が載った(最終更新 00:14 UTC)。Release のワークフローは再実行なしで終わった
- 0.8.0(2026年12月26日)でも同じだった。Marketplace へのアップロードが終わった(08:54 UTC)後、09:00 UTC に版の一覧に載った
- テスト: `@vscode/test-electron` で VS Code を起動し、手元でビルドした言語サーバーと話す(`npm test`。先に `cargo build -p yogolint`)。CI は ubuntu で xvfb を使って動かす
- `@vscode/vsce` は Node.js 22.12 以上が要る(ES モジュールを require するため)。CI とリリースは Node.js 24 を使う

### TypeScript

2026年12月3日に作った(手順5の1つ目)。0.5.0 として2026年12月10日に公開した。

- 対象のファイル: `.ts`・`.mts`・`.cts`(TypeScript の文法)と `.tsx`(TSX の文法)。文法は2つでも、設定 `languages` の名前はどちらも `typescript`。JavaScript(`.js`・`.jsx`)はまだ対象にしない
- 既定の `languages` を `["rust", "typescript"]` にした
- 文法は tree-sitter-typescript 0.23(crates.io の最新)。同梱の tags.scm は TypeScript に固有のシグネチャとインタフェースしか持たない(関数・クラスは JavaScript の tags.scm にある)。そのため、関数・クラス・メソッド・値は `queries/typescript/names.scm` に全て書いた

抽出する定義:

| 種別 | 定義 |
| --- | --- |
| function | 関数宣言、関数式・アロー関数を代入した変数、クラスのメソッド、インタフェースのメソッドのシグネチャ |
| type | クラス・インタフェース・型の別名・enum。大文字で始まる関数(React などのコンポーネントとコンストラクタ関数。名前は名詞句なので型として検査する) |
| value | 変数、配列の分割代入の名前、別名を付けた分割代入(`{ id: orderId }`)、引数、クラスのフィールド、インタフェースのプロパティ、getter・setter、for の変数、catch の変数 |
| constant | enum のメンバー、大文字と `_` だけの名前の変数(`MAX_RETRY`) |

抽出しない定義(名前が外部で決まるもの):

- `constructor` と、`override` を付けたメンバー(基底クラスが名前を決める)
- オブジェクトリテラルのメソッド(`{ activate() {} }`)。受け取る側が名前を決める
- `declare` の中(外部のライブラリや大域の宣言を書き写したもの)
- 多重定義のシグネチャとその引数。名前は実装の側で1度だけ検査する
- 分割代入で取り出しただけの名前(`const { id } = order`)。名前はオブジェクトの側で決まる
- 型引数(`<T>`)と名前空間。Rust と同じく検査しない

命名の慣習:

- 関数名の先頭語は動詞か述語接頭辞にする(既定の `allow` は verb・prefix)。Rust と違って getter は `get` を付けたアクセサで書け、フィールドとして検査するため
- ミドルウェアが次を呼ぶ関数の引数 `next`(Express・Koa・Hono の慣習)は、標準の用語として名詞で許す
- private な名前の `#`(`#secretKey`)は、`_` と同じく除いてから分割する
- 行単位の抑止コメントは Rust と同じ `//`

辞書: tech 層に、2つのリポジトリの両方に出た Web・TypeScript の語(dom・svg・iframe・jsx・tsx・href・jwt・unmount など)を足した。nouns 層に、テストで名詞として使う actual・expected を足した(Rust の `let expected` にも効く)。

計測(2026年12月3日・5日。既定の設定、release ビルド、Apple Silicon の MacBook)。tech 層の語と TypeScript の慣習(大文字で始まる関数を型とみなす、`next` を名詞で許す)は hono・excalidraw で決めたので、辞書づくりにも規則の調整にも使わないリポジトリを2つ加えた(vuejs/core・typeorm)。Rust の axum・rodio と同じ役目。2つを測るまで tech 層や規則は変えなかった:

| リポジトリ | 分野 | 版(コミット) | `.ts` 等 | `.tsx` | 行 | 所要時間 |
| --- | --- | --- | --- | --- | --- | --- |
| [hono](https://github.com/honojs/hono) | Web フレームワーク | v4.13.23(717dc17) | 428 | 32 | 97,113 | 0.87 秒 |
| [excalidraw](https://github.com/excalidraw/excalidraw) | 作図アプリ(React) | v0.18.1(a2ec288) | 259 | 257 | 133,419 | 0.79 秒 |
| [vuejs/core](https://github.com/vuejs/core)(辞書づくりに不使用) | UI フレームワークとコンパイラ | v3.5.47(4d464dc) | 488 | 5 | 171,644 | 0.80 秒 |
| [typeorm](https://github.com/typeorm/typeorm)(辞書づくりに不使用) | データベースの ORM | 1.1.4(a68efba) | 3,620 | 5 | 306,274 | 2.2 秒 |

| 項目 | hono | excalidraw | vuejs/core | typeorm |
| --- | --- | --- | --- | --- |
| 誤検出率(標準辞書＋ドメイン辞書、直す前) | 2.4% | 15.6% | **6.1%** | **11.4%** |
| 報告(標準辞書だけ) | 8,264 | 5,589 | 10,056 | 9,801 |
| 誤検出率(標準辞書だけ) | 7.4% | 27.2% | 15.3% | 17.7% |
| 報告(標準辞書＋ドメイン辞書) | 7,836 | 4,827 | 9,098 | 9,036 |
| **誤検出率(標準辞書＋ドメイン辞書)** | **2.0%** | **14.0%** | **5.3%** | **9.9%** |
| ドメイン辞書の語数 | 125 | 112 | 200 | 144 |

- 「直す前」は、vuejs/core・typeorm で見つかった2つの誤り(述語接頭辞で始まる真偽値の名前、接頭辞の sub)を直す前の値。辞書づくりに使わない2つの判定には、この値を使う。下の行は、2つを直した後(2026年12月5日)の値

- **4つとも完成の判定(20% 以下)を満たした。** 辞書づくりに使わない vuejs/core・typeorm も、直す前で 6.1%・11.4% だった。hono・excalidraw に合わせただけの結果ではない。
- 分類の基準は Rust と同じで、方針どおりの報告を正しい検出に数えた。hono の率が低いのは、Context の引数を `c`、要求・応答を `req`・`res` と書く慣習が多く(1文字の名前 1,918 件、`res`・`req` 1,991 件)、それらを正しい検出に数えたため。typeorm も、テストの連番の名前(`post1`・`category2` など 3,451 件)を正しい検出に数えた。
- ドメイン辞書は `yogolint words --format toml` の下書きから、略語・誤字・人名・英語以外の語・連結語(`firstname` など)を消したもの。vuejs/core は残った 225 語のうち、出現の多い 200 語(上限)を使った。
- vuejs/core はセミコロンを書かない(`.prettierrc` が `semi: false`)が、文法が読めない構文は 0 件だった。
- 2026年12月5日に、4つのリポジトリの分類を見直した。直す前の hono・excalidraw の値は、12月3日の初めの計測(1.9%・14.8%)より上がった。見直した点:
  - 新しい2つで見つかった誤検出の区分(下の表の「新」)を、hono・excalidraw にも当てた。中でも述語接頭辞で始まる真偽値の名前は、12月3日には正しい検出に数えていた
  - hono・excalidraw に合わせすぎていた区分を絞った。座標の添字は x・y・z・p の後の数字だけにし、`n1`・`a11` のような連番は正しい検出にした。UI の `bar` は `progressBar` のような部品の名前だけにし、`foo`・`bar` の仮の名前は正しい検出にした。生成コードの符号は `ddd` のような1文字の繰り返しを除いた

標準辞書＋ドメイン辞書で残った誤検出(直す前。「新」は vuejs/core・typeorm で見つかった区分):

| 原因 | hono | excalidraw | vuejs/core | typeorm | 方針 |
| --- | --- | --- | --- | --- | --- |
| 分野の用語が避ける語に当たる(`ref`・`refs`、SQL の `drop`、コンパイラの `transform`、Vue の `setup`、`JSON.stringify` の `stringify`)。`ref` 以外は新 | 66 | 119 | 281 | 263 | 課題。ドメイン辞書に載せても避ける語の検査は外れない |
| 座標・数式の添字が連番に当たる(`x1`・`y2`・`p0`) | 2 | 419 | 15 | 4 | 手順7の「意味のある数字」と合わせて決める |
| 新: インタフェースを実装したメソッド(typeorm の各ドライバーの `rollbackTransaction` など)。シグネチャと同じ名前を実装ごとに重ねて報告する | 8 | 4 | 4 | 310 | 課題。Rust はトレイトの実装を検査しないが、TypeScript はどのメソッドがインタフェースを実装したかを構文から決められない |
| 関数を持つ値が動詞で終わる(`onClose`・`setShow`、引数 `done: () => void`、`vi.fn()` のモック) | 67 | 77 | 158 | 12 | 課題。型を見ないと関数か分からない |
| 新: 述語接頭辞で始まる真偽値の名前(`isActive`・`isOpen`)の末尾が名詞でない | 21 | 91 | 66 | 111 | 直した。is・has・can・should で始まる値・定数は末尾語の品詞を検査しない。直した後は excalidraw・vuejs/core に1件ずつ残る(was・did で始まる名前) |
| 新: SQL の句を名前にした引数(`ifExists`・`ifNotExists`) | 0 | 0 | 0 | 236 | 課題 |
| 新: 接頭辞の sub(`subTree`・`subQuery`)が略語 sub → subtraction に当たる | 8 | 0 | 12 | 44 | 直した。sub を禁止語にし、名前の最後の語のときだけ報告する。直した後は0件 |
| 型を作る型(型引数を取る別名 `Merge`・`ValueOf`)の末尾が名詞でない | 11 | 12 | 18 | 2 | 課題 |
| 新: 外部が名前を決めるメソッド(yargs のコマンドの `handler`・`builder`・`describe`) | 0 | 0 | 0 | 41 | 課題 |
| 新: 大文字で始まるがコンポーネントでない関数(デコレーター `ManyToMany`、演算子 `LessThan`)を型として検査する | 0 | 4 | 3 | 26 | 課題 |
| 生成コードの名前(emscripten の `viii`) | 0 | 14 | 0 | 1 | `exclude` で外す |
| 文脈で意味が変わる禁止語(UI の `bar`) | 0 | 13 | 0 | 2 | Rust と同じく `context-words` で扱う |
| React のクラスのライフサイクル(`componentDidMount`) | 0 | 12 | 0 | 0 | 課題(`override` を書かないため外せない) |
| 文法が読めない構文 | 5 | 0 | 0 | 0 | 下記 |

- 文法が読めない構文: セミコロンを書かないコードで、インタフェースに `<` で始まる呼び出しシグネチャが並ぶと、tree-sitter-typescript 0.23 は構文エラーにする。hono の 5 ファイルで定義 313 件を検査できなかった(`syntax-error` の情報として報告する)。文法の版を上げて直るかは確かめていない

### 真偽値の名前の直しの Rust での確認

2026年12月5日、TypeScript で直した2つ(述語接頭辞で始まる真偽値の名前、接頭辞の sub)と、名詞に足した actual・expected が Rust に効くかを、第1段階の6つのリポジトリで確かめた。main ブランチ(直す前)と feat/typescript ブランチを、同じドメイン辞書で比べた。

| 変化 | 件数 | 判定 |
| --- | --- | --- |
| テストの `expected`・`actual` の報告が消えた | 153 | 全て誤検出だった |
| `is_enabled`・`is_readable`・`should_remove` などの報告が消えた | 31 | 全て誤検出だった |
| 接頭辞の sub(`SubImage`・`SubMatch`・`sub_ms`)の報告が消えた | 12 | 誤検出だった |
| `sub_permits`(引き算の略)の報告が消えた | 1 | 見逃しになった |
| alacritty の `Sub` 演算のテスト名(`sub_wrap` など)の報告が消えた | 4 | どちらとも言えない |
| sub が名前の最後の語として残った | 10 | 正しい検出 4(`sub`・`actual_sub`)、誤検出 6(JWT の `sub`、PNG のフィルタ名 `Sub`、標準ライブラリと同じ名前の `checked_sub` など) |

消えた報告の多くを、分類のスクリプトは正しい検出に数えていた。1件ずつ判定し直した誤検出率(標準辞書＋ドメイン辞書):

| | ripgrep | tokio | alacritty | image | axum | rodio |
| --- | --- | --- | --- | --- | --- | --- |
| 直す前 | 4.3% | 1.3% | 4.1% | 2.6% | 0.9% | 1.6% |
| 直した後 | 0.2% | 0.9% | 2.3% | 1.4% | 0.6% | 0.7% |

- 新しい誤検出は無く、所要時間も変わらなかった(0.17〜0.87 秒)。
- 直した後の値は、スクリプトが正しい検出に数えた報告を全ては見直していない。

### is・has の後ろの動詞

2026年12月5日、真偽値の名前の例外で何を見逃すかを、Rust の6つと TypeScript の4つで調べた。例外を外した版と比べると、報告されなくなったのは 321 件だった。

- ほとんどは自然な名前だった(`isActive`・`isLoading`・`hasChanged`・`shouldRetry`)。
- is・has の後ろの動詞の原形が 50 件あった。37 件は英語の誤りで、全て typeorm の `isTableExist`・`isDatabaseExist` などだった(英語なら `tableExists` か `hasTable`)。13 件は、動詞を名詞として使う名前だった(alacritty の `is_redraw`、excalidraw の `isUnload`、vuejs/core の `hasAwait`・`__isTeleport`)。

2026年12月10日、is・has の後ろの、名詞・形容詞を兼ねない動詞の原形を報告するようにした(上の「品詞の規則」)。

- `isOpen` を報告しないよう、verbs 層の open・close・clear に形容詞の品詞を足した。
- 同じ 10 のリポジトリで測り直した。作業用フォルダが消えていたので、リポジトリを同じコミットで取り直し、ドメイン辞書を同じ手順で作り直した(Rust は 27〜146 語)。

| 変化 | 件数 | 内訳 |
| --- | --- | --- |
| 正しい検出が増えた | 37 | typeorm の `isTableExist` など |
| 誤検出が増えた | 13 | vuejs/core 10、excalidraw 2、alacritty 1。いずれも動詞を名詞として使う名前 |
| 語順の規則の報告が消えた | 11 | open・close・clear が動詞だけでなくなったため。正しい検出を失ったのは excalidraw の `polygonClose` だけ。他は誤検出か外部の名前(`endOpenTag`・`stateInterpolationClose`、標準ライブラリと同じ `env_clear`・`std_open`、WASI の `___wasi_fd_close`) |

- vuejs/core の誤検出 10 件は、teleport・appear・extends・await・unmount を名詞としてドメイン辞書に足すと全て消えた。
- 自己検査の報告は1件増えた(`has_include`)。`has_include_patterns` に名前を変えた。

### Python

2026年12月11日に作った(手順5の2つ目)。0.6.0 として2026年12月11日に公開した。

- 対象のファイル: `.py`。型スタブ(`.pyi`)は外部の型を書き写したものが多いので、まだ対象にしない
- 既定の `languages` を `["rust", "typescript", "python"]` にした
- 文法は tree-sitter-python 0.25(crates.io の最新)。同梱の tags.scm はモジュール直下の代入を全て定数として捕捉するので使わず、`queries/python/names.scm` に全て書いた
- Python には宣言が無い。同じ有効範囲(関数・lambda・クラス・モジュール)で同じ名前に代入し直したときは、最初の代入だけを検査する。インスタンス属性(`self.total = 0`)の有効範囲はクラス
- 行単位の抑止コメントは `# yogolint-disable-next-line`

抽出する定義:

| 種別 | 定義 |
| --- | --- |
| function | 関数、メソッド |
| type | クラス、型の別名(`type OrderId = int`)、大文字で始まり小文字を含む名前への代入(`JsonValue = dict[str, Any]`) |
| value | 変数(タプルの代入を含む)、インスタンス属性(`self.order_id`)、引数、`for` と内包表記の変数、`with ... as`・`except ... as` の名前、`:=` の名前、`@property`・`@cached_property`・setter・`@computed_field` の関数、`@pytest.fixture` の関数 |
| constant | 大文字と `_` だけの名前への代入(`MAX_RETRY`) |

抽出しない定義(名前が外部で決まるもの):

- 前後に `__` を付けた名前(`__init__`・`__all__`)と、前後に `_` を1つずつ付けた名前(IPython の `_repr_html_`、enum の `_missing_`)
- メソッドの第1引数の `self`・`cls`、演算子のメソッドの相手 `other`
- `@override` を付けたメソッド、`@overload` を付けた多重定義のシグネチャとその引数
- unittest・pytest が名前で呼ぶ関数(`setUp`・`teardown_method`)、`pytest_` で始まるフック、pytest の組み込みのフィクスチャを受け取る引数(`monkeypatch`・`tmp_path`)
- ファイルのように振る舞うクラスのメソッド(`io.IOBase` の `fileno`・`isatty`・`seek` など)とその引数
- 属性を同じ名前で取り出しただけの変数(`append = result.append`)
- import の名前と別名、`global`・`nonlocal`、`self` 以外の属性への代入、match 文のパターンの名前

命名の慣習:

- 関数名の先頭語は動詞か述語接頭辞にする(TypeScript と同じ)。getter は `@property` で書け、フィールドとして検査するため。PEP 8 は関数名の品詞を決めていない
- 関数名の先頭の `decorator`・`wrapper`(デコレーターの中で包む関数)と `main`(スクリプトの入口)は許す
- `test` で始まる関数(pytest・unittest が集めるテスト)と、route に登録する関数(`@app.route("/")`・`@router.get("/")`。名前はエンドポイントの名前で、`index` とも `create` とも書く)は、Rust のテスト関数と同じく品詞と語順を検査しない

辞書:

- tech 層に、flask・rich の両方に出た未知語・連結語(dataclass・datetime・dict・environ・iterable・kwarg・kwargs・mixin・py)を足した
- nouns 層に callable(Python の型ヒントの `Callable`)と mock を足し、time・list・stream・tag に動詞の品詞を足した(`time_wrapping`・`list_commands`)
- -er・-ers を外して辞書を引いた語(deserializer → deserialize、getters → get)は、動詞でなく名詞として扱う。動作主の名詞(serializer・tokenizer・invoker)で、全ての言語に効く

計測(2026年12月11日。既定の設定、release ビルド、Apple Silicon の MacBook)。TypeScript と同じく、tech 層と規則は flask・rich で決め、辞書づくりにも規則の調整にも使わない black・pydantic を測るまで変えなかった。Python のファイルだけを測った(pydantic は Rust の pydantic-core を含む)。black・pydantic は、それぞれの `pyproject.toml` が整形・lint から外すフォルダ(black の `tests/data`・`profiling`、pydantic の `pydantic/v1`・`tests/mypy`)を `exclude` で外した。整形の試験の入力や旧版のコードで、利用者も外すため:

| リポジトリ | 分野 | 版(コミット) | `.py` | 行 | 所要時間 |
| --- | --- | --- | --- | --- | --- |
| [flask](https://github.com/pallets/flask) | Web フレームワーク | 3.1.3(22d9247) | 83 | 17,889 | 0.18 秒 |
| [rich](https://github.com/Textualize/rich) | 端末の表示 | v15.0.0(6ac483c) | 213 | 51,866 | 0.36 秒 |
| [black](https://github.com/psf/black)(辞書づくりに不使用) | コードの整形 | 26.12.0(d90b523) | 70 | 30,160 | 0.31 秒 |
| [pydantic](https://github.com/pydantic/pydantic)(辞書づくりに不使用) | データの検証 | v2.14.4(1642a81) | 375 | 161,491 | 0.97 秒 |

| 項目 | flask | rich | black | pydantic |
| --- | --- | --- | --- | --- |
| 誤検出率(標準辞書＋ドメイン辞書、直す前) | 13.9% | 2.8% | **1.9%** | **8.9%** |
| 報告(標準辞書だけ) | 1,406 | 1,616 | 2,092 | 18,396 |
| 誤検出率(標準辞書だけ) | 25.0% | 30.6% | 19.9% | 19.9% |
| 報告(標準辞書＋ドメイン辞書) | 1,231 | 1,166 | 1,714 | 16,264 |
| **誤検出率(標準辞書＋ドメイン辞書)** | **13.9%** | **2.8%** | **1.1%** | **8.8%** |
| ドメイン辞書の語数 | 68 | 77 | 103 | 200 |

- **4つとも完成の判定(20% 以下)を満たした。** 辞書づくりに使わない black・pydantic も、直す前で 1.9%・8.9% だった。
- 「直す前」は、black・pydantic で見つかった3つの誤り(`main`、pytest のフック、`@computed_field`)を直す前の値。辞書づくりに使わない2つの判定には、この値を使う。直す前の標準辞書だけの値は 20.4%・20.0%。
- 分類の基準は Rust・TypeScript と同じで、方針どおりの報告を正しい検出に数えた。`is_` の無い真偽値の名前(`expand: bool`・`visible`)、動詞の名前の引数(rich の `justify`、pydantic の `include`)、略語(flask の `rv`・`bp`、`exc`・`tb`)、1文字の名前(`except ... as e`)、pydantic の検証の引数の `info` は正しい検出にした。
- ドメイン辞書は `yogolint words --format toml` の下書きから、略語・誤字・仮の名前・文法の記号の名前(black の `lpar`・`vbar`)を消したもの。pydantic は残った 229 語のうち、出現の多い 200 語(上限)を使った。

flask・rich で見つけて、black・pydantic を測る前に直したこと:

- `@property` の行に注釈(`# type: ignore[override]`)があると、フィールドにならなかった
- pytest のフィクスチャ(`def app():`)を関数として検査していた。値として検査する
- route に登録する関数(`def hello():`)を、関数名の先頭語で報告していた
- 組み込みのフィクスチャの引数、ファイルの作法のメソッド、`other`、属性の別名、前後に `_` を1つずつ付けた名前を抽出していた
- deserializer・getters などの動作主の名詞を、動詞として報告していた。mock・time・list・stream・tag・callable の品詞が辞書に無かった

標準辞書＋ドメイン辞書で残った誤検出(直した後。「新」は black・pydantic で見つかった区分):

| 原因 | flask | rich | black | pydantic | 方針 |
| --- | --- | --- | --- | --- | --- |
| フレームワークに登録する関数を、出来事や役目の名前で書く(`@app.before_request def before_request()`、`@app.errorhandler(500) def internal_server_error()`、pydantic の `@field_validator` を付けた関数) | 101 | 1 | 4 | 160 | 課題。TypeScript の React のライフサイクルに近い。デコレーターから登録かどうかを決められない |
| 新: 標準ライブラリの用語が禁止語に当たる(`sys.exc_info` に合わせた `pytest.raises(...) as exc_info`) | 7 | 0 | 7 | 756 | 課題。語でなく識別子全体で許す仕組みが要る |
| 新: 分野の用語が避ける語に当たる(JSON Schema の `$ref`・`$defs` の ref・defs) | 0 | 0 | 0 | 448 | 課題。TypeScript の ref と同じ |
| デコレーター・コンテキストマネージャーを返す関数を名詞で書く(Flask の `route`・`errorhandler`、`login_required`、`timer`) | 23 | 3 | 0 | 0 | 課題 |
| 新: 名前の衝突を避ける接頭辞(pydantic の公開 API の `model_dump` など、利用者が上書きする `model_post_init`) | 0 | 0 | 0 | 72 | 課題 |
| 分野の用語が禁止語・避ける語に当たる(Flask の `context_processor`、端末の `erase`) | 22 | 3 | 0 | 0 | 課題 |
| 標準ライブラリ・外部の作法が決めるメソッド(dict の `setdefault`、tzinfo の `utcoffset`、click の `command`、`next = __next__`) | 12 | 3 | 2 | 0 | 課題 |
| 関数を持つ値が動詞で終わる(`push = stack.append`、関数を返すフィクスチャ `invoke`) | 6 | 15 | 0 | 0 | 課題。TypeScript と同じく型を見ないと分からない |
| 辞書の品詞(rich の `sunder`、black の `shutdown`・`cleanup`、ドメイン辞書に動詞として載せた `dedents`) | 0 | 5 | 5 | 0 | ドメイン辞書で直せる |
| クラスメソッドの別のコンストラクタを名詞で書く(`Color.default()`) | 0 | 3 | 0 | 0 | 課題 |
| 新: スクリプトの入口 `main` | 0 | 0 | 4 | 3 | 直した。関数名の先頭に許す |
| 新: pytest のフック(`pytest_configure`) | 0 | 0 | 7 | 4 | 直した。抽出しない |
| 新: pydantic の `@computed_field` を関数として検査する | 0 | 0 | 0 | 13 | 直した。`@property` と同じくフィールドとして検査する。pydantic の中だけで使う `@classproperty` の1件は残る |

Rust・TypeScript への影響: 辞書の変更(-er の名詞、mock・time・list・stream・callable・dict・py)は全ての言語に効く。第1段階の6つと TypeScript の4つで、main ブランチと同じドメイン辞書で比べると、報告が 144 件減り 4 件増えた。減ったのは deserializer・Tokenizer・Authorizer など動作主の名詞(57 件)、`fetchMock` などの mock(48 件)、`streamText`・`listWithCounts` などの関数名(30 件)、py・callable・dict(9 件)で、全て誤検出だった。増えた4件は vuejs/core の関数の名前 `getter`・`invoker`・`replacer` で、動詞から名詞になったため関数名の先頭語で報告した。値として渡す関数で、どちらとも言えない。

### Java

2026年12月11日に作った(手順5の3つ目)。0.7.0 として2026年12月12日に公開した。

- 対象のファイル: `.java`
- 既定の `languages` を `["rust", "typescript", "python", "java"]` にした
- 文法は tree-sitter-java 0.23(crates.io の最新)。同梱の tags.scm はクラス・インタフェース・メソッドしか持たないので使わず、`queries/java/names.scm` に全て書いた
- 行単位の抑止コメントは `// yogolint-disable-next-line`

抽出する定義:

| 種別 | 定義 |
| --- | --- |
| function | メソッド |
| type | クラス、インタフェース、enum、record、注釈の型(`@interface`) |
| value | フィールド、ローカル変数、引数(可変長を含む)、record の成分、注釈の要素(`int count() default 3;`)、拡張 for の変数、try-with-resources の変数、`catch` の引数、lambda の引数、`instanceof` とレコードのパターンの名前 |
| constant | enum の定数、大文字と `_` だけの名前の変数・フィールド(`static final int MAX_RETRY`、インタフェースの定数) |

抽出しない定義(名前が外部で決まるもの):

- コンストラクタ(名前はクラス名)
- `@Override` を付けたメソッドと、無名クラスのメソッド(`new Runnable() { public void run() {} }`)
- 入口の `static void main`
- 使わない例外の `ignored`・`ignore`・`expected`(`catch (IOException ignored)`)と、使わない変数・引数の `ignored`・`ignore`・`unused`。IntelliJ・Error Prone が未使用の警告を外す名前
- パッケージ、import、型引数、ラベル、モジュール(`module-info.java`)

命名の慣習:

- 関数名の先頭語は検査しない(Rust と同じ)。属性を返すメソッドは名詞句で書くため(Effective Java の項目 68、JDK の `size()`・`hashCode()`、record が作る `name()`)。静的ファクトリは前置詞で書く(`List.of`)。代わりに語順の規則で日本語の語順を捕まえる
- 型名の末尾語は名詞か形容詞にする。インタフェースを形容詞で書くため(JDK の `Comparable`・`Runnable`)
- 注釈の型(`@interface`)は品詞を検査しない。注釈は宣言に付ける指示や条件で、動詞・前置詞で書く(JDK の `@Override`・`@SuppressWarnings`、Gson の `@Since`)
- JDK の用語: next は名詞(`Iterator.next()`)、increment・decrement は動詞と名詞(`AtomicInteger.incrementAndGet()`)
- JUnit のテスト(`@Test`・`@ParameterizedTest`・`@RepeatedTest`・`@TestFactory`・`@TestTemplate` を付けたメソッドと、JUnit 3 の `test` で始まるメソッド)は、Rust のテスト関数と同じく品詞と語順を検査しない

全ての言語に効く変更(jsoup・commons-lang で見つけた):

- テスト関数の先頭語の、関数名の先頭でだけ禁止する語・言い換える語(handle・do・convert・check)を報告しない。テスト名は文で書き、先頭語は文の動詞(`handlesEmptyInput`、`doesNotExpandEntities`)
- 値・定数の名前で、`to` の後ろの動詞は品詞を検査しない。不定詞で、目的を表す(`valueToFind`、`items_to_remove`)

辞書:

- tech 層に、jsoup・commons-lang の両方に出た未知語・連結語(accessor・appendable・behaviour・cdata・charset・codepoint・hashcode・iso・javadoc・jdk・spliterator・ssl・tls・utf と、動詞の prepend・unescape)を足した

計測(2026年12月11日。既定の設定、release ビルド、Apple Silicon の MacBook)。tech 層と規則は jsoup・commons-lang で決め、辞書づくりにも規則の調整にも使わない gson・mockito を測るまで変えなかった。Java のファイルだけを測った(mockito は Kotlin のファイルを 17 個含む):

| リポジトリ | 分野 | 版(コミット) | `.java` | 行 | 所要時間 |
| --- | --- | --- | --- | --- | --- |
| [jsoup](https://github.com/jhy/jsoup) | HTML の構文解析 | jsoup-1.24.1(5e3c284) | 216 | 65,761 | 0.40 秒 |
| [commons-lang](https://github.com/apache/commons-lang) | 標準ライブラリの補い | rel/commons-lang-3.22.0(562de6e) | 638 | 213,292 | 0.97 秒 |
| [gson](https://github.com/google/gson)(辞書づくりに不使用) | JSON の変換 | gson-parent-2.15.0(fcd4169) | 264 | 57,131 | 0.39 秒 |
| [mockito](https://github.com/mockito/mockito)(辞書づくりに不使用) | テストのモック | v5.25.0(32938e6) | 1,016 | 102,838 | 0.78 秒 |

| 項目 | jsoup | commons-lang | gson | mockito |
| --- | --- | --- | --- | --- |
| 誤検出率(標準辞書＋ドメイン辞書、直す前) | 3.1% | 0.4% | **2.4%** | **2.3%** |
| 報告(標準辞書だけ) | 6,212 | 11,326 | 3,188 | 4,717 |
| 誤検出率(標準辞書だけ) | 11.1% | 11.9% | 25.6% | 19.8% |
| 報告(標準辞書＋ドメイン辞書) | 5,692 | 10,027 | 2,390 | 3,833 |
| **誤検出率(標準辞書＋ドメイン辞書)** | **3.1%** | **0.4%** | **0.6%** | **0.8%** |
| ドメイン辞書の語数 | 101 | 95 | 46 | 96 |

- **4つとも完成の判定(20% 以下)を満たした。** 辞書づくりに使わない gson・mockito も、直す前で 2.4%・2.3% だった。
- 「直す前」は、gson・mockito で見つかった2つの誤り(注釈の型の品詞、使わない値の `unused`・`ignored`)を直す前の値。辞書づくりに使わない2つの判定には、この値を使う。直す前の標準辞書だけの値は 26.6%・20.7%。
- 分類の基準は Rust・TypeScript・Python と同じで、方針どおりの報告を正しい検出に数えた。形容詞・分詞で終わる値の名前(commons-lang の `fromInclusive`、jsoup の `clean`・`parsed`)、略語(jsoup の `doc`、commons-lang の `str`)、`Object object`・`obj`、予約語を避けた `clazz`、仮の名前(`foo`・`dummy`・`doSomething`)、形容詞・動詞の enum 定数(jsoup の `TagOpen`・`GET`)は正しい検出にした。
- ドメイン辞書は `yogolint words --format toml` の下書きから、略語・誤字・仮の名前・人名・地名を消したもの。

jsoup・commons-lang で見つけて、gson・mockito を測る前に直したこと:

- 属性を返すメソッド(jsoup の `html()`・`text()`、commons-lang の `lastIndexOf`・`between`)を、関数名の先頭語で報告していた
- テスト名の先頭の handles・does(`handlesFakeGzipFile`)を禁止語で報告していた
- `valueToFind`・`toRemove` の末尾の動詞を報告していた
- `Iterator.next()` に合わせた値の `next`、`incrementAndGet` の語順、`Comparable` などの形容詞のインタフェースを報告していた
- 使わない例外の `catch (DOMException ignored)` を報告していた

標準辞書＋ドメイン辞書で残った誤検出(直した後。「新」は gson・mockito で見つかった区分):

| 原因 | jsoup | commons-lang | gson | mockito | 方針 |
| --- | --- | --- | --- | --- | --- |
| 分野の用語が禁止語に当たる(RFC 3986 の base URI と HTML の `<base>`、XML の processing instruction、DOM の data、CPU の processor) | 168 | 27 | 0 | 0 | 課題。Python の `context_processor` と同じ |
| 新: ライブラリの公開 API の名前(Mockito の `doReturn`・`doThrow`) | 0 | 0 | 0 | 17 | 課題。名前は利用者に公開した API で変えられない |
| JDK の名前の作法(`intValue`、型の変換 `intToHex`) | 0 | 10 | 12 | 3 | 課題。int は型の名前を重ねる接頭辞として禁止している |
| 新: 形容詞で書くインタフェースの名前で値を呼ぶ(`AutoCloseable closeable`) | 0 | 1 | 0 | 11 | 課題。型を見ないと分からない |
| Maven Failsafe の結合試験のクラス名の接尾辞 IT(`ConnectIT`) | 9 | 0 | 2 | 0 | 課題 |
| JDK の名前を写す(`StandardCharsets.UTF_16BE` の BE) | 0 | 1 | 0 | 0 | 課題 |
| 新: 注釈の型を動詞・前置詞で書く(Gson の `@Since`・`@Until`、Mockito の `@InjectMocks`、commons-lang の `@DiffExclude`) | 0 | 5 | 2 | 2 | 直した。注釈の型は品詞を検査しない |
| 新: 使わない値を `unused`・`ignored` と呼ぶ(Error Prone・IntelliJ の作法。`JsonToken unused = reader.peek();`) | 2 | 3 | 42 | 55 | 直した。抽出しない |

他の言語への影響: テスト関数の先頭語と、`to` の後ろの動詞の変更は全ての言語に効く。第1段階の6つ、TypeScript の4つ、Python の4つで main ブランチと同じドメイン辞書で比べると、報告が 119 件減り、増えた報告は無かった。減ったのは `to` の後ろの動詞の値(`elementsToRemove`・`items_to_remove` など 63 件)と、テスト関数・route の関数の先頭語(tokio の `handle_aborts_task_on_drop`、image の `check_references`、flask の `do_set` など 56 件)。

### 数字が入る名前

2026年12月12日、Java の検査を直したときに、JUnit 3 のテストかを入れる変数 `junit3` が連番の禁止パターン(エラー)に当たった。製品名と版が一続きの名前なので、連番として報告しないように直した。

- 連番の禁止パターンは、識別子の数字が全て「辞書に数字込みで載っている語」の一部なら当てはめない。この仕組みはそのままにし、tech 層に語を足した
- 足した語: junit3〜junit5、ipv4・ipv6、inet4・inet6(Java の `Inet4Address`)、http2・http3、html5、woff2、mp3、iso8601・iso8859、JWT の署名方式(hs256・rs256・es256・ps256 と 384・512)、aarch64、他の言語の固定長の数値型(int8〜int64、uint8〜uint64、float32・float64)
- 「tech 層の語＋数字は全て許す」という一般則は採らなかった。gson の `json1`・`json2`(16 件)、vuejs/core の `node1`〜`node5`(21 件)、jsoup の `html1`・`html2` は本当の連番で、一般則ではこれらを見逃す。同じ理由で html4・uuid4・s3・h2 は加えなかった(jsoup の `html4`、typeorm の `uuid4`、`h1`〜`h6` は連番)

計測に使った 18 のリポジトリ(第1段階の6つ、TypeScript の4つ、Python の4つ、Java の4つ)を標準辞書だけで検査して比べた。報告は 103,864 件から 103,752 件になり、114 件減って 2 件増えた。

- 減った 114 件: 連番 58 件(hono の `ipv4`・`ES256`、pydantic の `ipv6`、typeorm の `inet4`・`int64`、axum の `http2`、jsoup の `html5` など)、未知語 51 件(`convertIPv4ToBinary` の ipv、`test_ipv6address_type` の ipv6address など)、禁止語 3 件(typeorm の PostgreSQL の型 `int8range` の int)、その他 2 件
- 増えた 2 件: 連番のエラーに隠れていた未知語 `inet`(gson の `testInetAddressSerializationAndDeserializationIpv6`)と、関数名の先頭語の報告が uint から uint8 に替わったもの(typeorm の `uint8ArrayToHex`)

連番の報告は 11,049 件から 10,991 件になった。残りのうち、数字に意味がある名前は次のとおり。手順7(意味のある数字)の一部として扱った。

| 数字の意味 | 例 | 件数 | 方針 |
| --- | --- | --- | --- |
| 課題番号 | commons-lang の `testLang100`・`testLANG1000`・`testIsParsableFullWidthUnicodeJDK8326627` | 81 | カテゴリ「課題番号」を作った(下記) |
| 製品の版 | commons-lang の `JAVA_9`〜`JAVA_28`、black の `PY33`〜`PY315`、pydantic の `PydanticDeprecatedSince20`、gson の `testJava8` | 47 | カテゴリ「版」を作った(下記) |
| 名前の後ろの版 | hono の `apiGatewayResponseV2`、pydantic の `SubNetV6`・`ModelV2`、typeorm の `PostV2` | 29 | カテゴリ「版」を作った(下記) |
| 時刻 | typeorm の移行のクラス名 `CreatePostTable1656926770819` | 35 | カテゴリを作らない。TypeORM の移行に限られるので、移行のファイルを `exclude` で外す |
| 数量そのもの | hono の `charactersOf255`、commons-lang の `cal1970`・`MINUTES_59`、image の `Lanczos3` | (数えていない) | カテゴリを作らない。連番と見分けられない |

#### 版と課題番号のカテゴリ

2026年12月12日、辞書に `[numbers]` の表を加え、数字の意味のカテゴリ「版」(`version`)と「課題番号」(`issue`)を作った。書き方は「辞書形式」の節にある。

- 語と、すぐ後ろの数字(`_` を挟んでもよい)を1つの語にまとめる(`JAVA_9` → java9、`ResponseV2` → v2)。まとめた語は名詞として判定し、連番の禁止パターンでは数字を辞書の語の一部として数える。1文字の語(v)だけ前に別の語を求めるのは、`v1`・`v2` だけの名前が値の連番だから
- 別の表にしたのは、`[[terms]]` に載せると語が単独でも許す語になるため(`lang` を略語として報告しなくなる)。`[numbers]` の語は数字が付いたときだけ効く
- 標準辞書の版の語は、18 のリポジトリで版を表していた java・py・python・since・v にした。jdk は commons-lang の `JDK8326627` のように課題番号にも使うので、標準辞書に載せない

標準辞書だけで18のリポジトリを検査し、前の手順(製品名・規格名の語)と比べた。報告は 103,752 件から 103,560 件になり、199 件減って 7 件増えた。

- 減った 199 件: 連番 75 件(上の表の「製品の版」「名前の後ろの版」。`uuidv4` は語が uuidv になるので残る)、短い語 `v` 124 件(tokio の `connect_v4`・`set_tclass_v6`、pydantic の `test_v1_validator_deprecated`・`ip_v4_network_validator`、hono の `baseV2Event`、excalidraw の `BACKEND_V2_GET` など)
- 短い語 `v` の 124 件のうち、alacritty の4件(`size_v1`・`stroke_size_v2` などの v は vertical)は版ではなく、正しい検出を見逃すようになった。残りは IP の版や API の版で、版として読める
- 増えた 7 件: 連番のエラーに隠れていた未知語 `pydantic`(`PydanticDeprecatedSince20` など。ドメイン辞書に載せる語)

課題番号は、commons-lang に `issue = ["lang", "jira", "jdk"]` のドメイン辞書を付けて比べた。報告は 11,298 件から 11,184 件になり、116 件減って 2 件増えた。

- 減った 116 件: 連番 81 件(上の表の「課題番号」)、未知語 `lang` 35 件(`testContains_LANG_1261`・`LANG1261ParentObject`・`Lang1703Test` など)
- 増えた 2 件: 連番のエラーに隠れていた未知語・連結語(`testJiraLang281` の jira、`testIsParsableFullWidthUnicodeJDK8326627` の parsable)。jira の後ろは数字でないので組にならない

## 正式版(1.0.0)までの計画

2026年12月24日に決定。優先 A と B の項目を全て正式版に含め、C は 1.0.0 の後に回す。

優先順位は、**1.0.0 を公開した後に変えると、利用者の設定・辞書・CI が動かなくなるか**を第一の基準にした。

| 優先 | 意味 |
| --- | --- |
| A | 1.0.0 の後に変えると互換が壊れる。1.0.0 の前に決めて作る |
| B | 後から足しても互換は壊れないが、正式版の使い勝手を左右する。1.0.0 に含める |
| C | 1.0.0 の後でよい |

### 項目の一覧

| 番号 | 優先 | 内容 | 規模 | 正式版に含めるか |
| --- | --- | --- | --- | --- |
| A1 | A | 辞書の項目 `ja`・`definition` を `description` の1つにまとめる | 小 | 含める |
| A2 | A | 関連ファイルの名前と置き場所を、リポジトリの根の `yogolint.toml` と `.yogolint/` フォルダに固定する | 中 | 含める |
| A3 | A | `yogolint dicts export` を、`.yogolint/dicts/general/` フォルダへの参照用の読み取り専用の書き出しにし、標準辞書を層ごと差し替える機能をやめる。ドメイン辞書の下書きの手順も改める | 小 | 含める |
| A4 | A | 重なる設定項目(`ignore-paths`)と、使っていない辞書の項目(`[[deny]]` の `pos`)を減らす | 小 | 含める |
| A5 | A | 1.0.0 から何の互換を守るかを決めて文書にする | 小 | 含める |
| A6 | A | 下位のフォルダで実行しても、親をたどって `yogolint.toml` か `.yogolint/` フォルダを見つける | 小 | 含める |
| A7 | A | 同じ禁止語が標準辞書とドメイン辞書にあれば、ドメイン辞書の項目を使う | 小 | 含める |
| B1 | B | VSCode: 未知語をクイックフィックスでドメイン辞書に加える | 中 | 含める |
| B2 | B | VSCode: ワークスペースの全てのファイルを検査し、「問題」パネルに出す | 中 | 含める |
| B3 | B | VSCode: 未知語を出現回数の多い順に一覧し、そこから辞書に加える | 中 | 含める |
| B4 | B | VSCode: ベースラインを記録するコマンド。新しく記録する報告の件数を示し、確かめてから記録する | 小 | 含める |
| B5 | B | VSCode: `yogolint.toml` と `.yogolint/dicts/domain.toml` を作るコマンドと、標準辞書を参照用に書き出すコマンド | 小 | 含める |
| B6 | B | README.md と拡張の README を、拡張だけで始める手順を先にして書き直す。仕様書の古い記述も直す | 中 | 含める |
| B7 | B | 公開前の確認。18 のリポジトリでの報告の比較と、拡張のテストの macOS・Windows での実行 | 中 | 含める |
| B8 | B | 直した分だけをベースラインから除く `yogolint baseline --prune` を足す | 小 | 含める |
| B9 | B | VSCode: 起動した後にワークスペースへ加えたフォルダも検査する | 小 | 含める |
| B10 | B | yogolint 自身のコードの報告(警告 38 件、情報 161 件)を整理する | 中 | 含める |
| B11 | B | 1文字の名前を、使う範囲が狭ければ報告しない | 中 | 含める |
| C1 | C | クイックフィックスで名前を変える(`retrieveOrder` → `getOrder`) | 中 | 含めない |
| C2 | C | `yogolint build-dict`(cspell 用の .txt) | 小 | 含めない |
| C3 | C | 略語の展開先を複数示す(caps は captures か capacity か) | 小 | 含めない |
| C4 | C | 他のクレートの型名と同じ名前の値。型情報が要る | 大 | 含めない |
| C5 | C | 型情報が要る検査(真偽値に is / has を求める)、対語の整合検査 | 大 | 含めない |
| C6 | C | 辞書と仕様書の用語集の照合 | 中 | 含めない |
| C7 | C | Open VSX への公開、報告の文の英語版、対応する言語の追加 | 中〜大 | 含めない |
| C8 | C | 抽出していない構文の名前を検査するか決める(`if let`・`match` のパターン、モジュール、型引数など) | 中 | 含めない |
| C9 | C | 細かい誤検出を直す(did・was などで始まる真偽値、`Lens` を len の複数形とみなす、など) | 小 | 含めない |
| C10 | C | 標準辞書を層ごと差し替える機能(1.0.0 ではやめる。必要になれば将来の拡張として足す) | 中 | 含めない |

### 残っている課題との対応

2026年12月24日に、この仕様書と `docs/yogolint_checks.md`、コードから、残っている課題を洗い出して突き合わせた。

| 残っている課題 | 書いてある所 | 計画 |
| --- | --- | --- |
| build-dict | 「## 第2段階の計画」の表の6 | C2 |
| 他のクレートの型名と同じ名前の値(85 件) | 「### 第1段階の結論」の表 | C4 |
| 略語の展開先が1つしか示せない | 同上 | C3 |
| 意味のある数字のうち、版・課題番号でない物(`rotate90`・`Smpte2084`・`SelectTab1`) | 同上 | 機能は足さない。数字込みの語をドメイン辞書に登録すれば報告されなくなる(main ブランチで `rotate90` と `Smpte2084` で確かめた)。この方法を B6 で README.md に書く |
| 文脈による禁止語の誤検出(端末の master、UI の bar、tokio の Handle。33 件) | 同上 | 機能は足さない。`ignore-words` か抑止コメントで外す。A7 を行えば、重大度や検査する位置をドメイン辞書で変えられる |
| 型情報が要る検査、対語の整合検査 | 「## 未決事項と今後の拡張」 | C5 |
| 用語集との照合 | 同上 | C6 |
| クイックフィックスでの名前の変更 | 同上 | C1 |
| did・was・will・does・needs で始まる真偽値 | `docs/yogolint_checks.md` の「### 見つかった問題」の3 | C9 |
| 抽出していない構文。理由が記録されていない | `docs/yogolint_checks.md` の「#### 種別に入れていない構文」 | C8 |
| 原形化で lens が len に当たる | 「### 冠詞の a と Rust 標準の用語の直しの後の再計測」 | C9 |
| 語順の規則は今後の検討で変わりうる | 「## 実装で設計書から変えた点」 | 今のままとし、変えるときは A5 の「抽出と判定の改善」として扱う |
| 言語サーバーで、消した型名が読み直すまで残る | 「### 言語サーバー」 | 直さない。設定か辞書の保存、または再起動で消える |

次の物は、検討して行わないと決めたので、計画に入れない: 規則の一覧の表示、text 形式の報告の並びの変更、「技術用語＋数字」を全て許す一般則、時刻・数量の数字のカテゴリ(「### 数字が入る名前」)。

### 版の区切り

| 版 | 内容 |
| --- | --- |
| 0.8.0 | A1〜A7 と、B10 のうち標準辞書と判定に関わる直し。互換を壊す変更をこの版に集め、利用者が設定と辞書を直すのを1回で済ませる。未公開の `[numbers]` の表もこの版で出す。A7 で報告が変わるので、18 のリポジトリでの比較(B7)をこの版でも行う |
| 0.9.0 | B1〜B6 と B8〜B11。B7 の確認もこの版で行う |
| 1.0.0 | 0.9.0 を実際のリポジトリで使って見つかった問題だけを直す。新しい機能は入れない |

### A1. 辞書の項目 `ja` の名前

`ja` は言語コードなので、`en` や `zh` も書けるように見える。実際には言語を切り替える仕組みは無い。

`ja` と `definition` をやめ、`description` の1つにする(2026年12月24日に決定)。

```toml
[[terms]]
word = "shukka"
pos = "noun"
description = "出荷"
```

- `ja` だけを `description` に改める案は勧めない。既にある `definition` と意味が近く、どちらに何を書くか迷う。
- 今の yogolint は `ja` も `definition` も読み込むだけで、検査にも報告にも使っていない。まとめても検査の結果は変わらない。
- 失う物: 訳語だけを取り出せなくなる。「## 未決事項と今後の拡張」の、日本語用語(ja欄)と識別子の対応表(C6)を作るなら、訳語だけの項目を後から足す。項目を足すのは互換を壊さない。
- 直す所: `dict.rs` の `Term` 型、標準辞書 `general-verbs.toml` の `definition` 58 件、`dicts/domain.toml` の 33 語、`yogolint words --format toml` の下書き、文書の例。
- 古い項目名が書かれていたら、「`ja` は `description` に変わった」と直し方を示して終了コード 2 にする。
- 辞書の `version` は 1 のままにする。古い項目名は上のとおり名前で見分けられる。

### A2. 関連ファイルの置き場所

2026年12月24日に、次の構造に決定した。

```text
yogolint.toml              設定(今までどおり)
.yogolint/
  baseline.json            ベースライン
  dicts/
    domain.toml            ドメイン辞書(yogolint が読む唯一の辞書ファイル)
    general/               標準辞書の書き出し先。参照用で、yogolint は読まない(A3)
      verbs.toml
      nouns.toml
      abbrev.toml
      deny.toml
      english.toml
      tech.toml
```

今の版からの移し方:

| 今 | 0.8.0 から |
| --- | --- |
| `yogolint.toml` | `yogolint.toml`(名前も場所も変えない。`dictionaries` と `baseline` の項目を消す) |
| `.yogolint-baseline.json`(設定の `baseline` で変えられる) | `.yogolint/baseline.json` |
| 設定の `dictionaries` に書いたドメイン辞書 | `.yogolint/dicts/domain.toml` |

決めるまでに検討した案:

- 設定を `.yogolint/` フォルダの中に置く案は採らない。設定は全体を制御するので根に置く。ESLint も根に置いている。
- 根に `yogolint.toml`・`yogolint-domain.toml`・`yogolint-baseline.json` を並べ、`.yogolint/` フォルダをやめる案は採らない。標準辞書の書き出し先も含めて、設定の他は1つのフォルダにまとめる。

働き:

- `.yogolint/` フォルダは、`yogolint.toml` と同じフォルダに置く。どちらか一方だけでもよい。`yogolint.toml` が無ければ、設定は既定値にする。
- 設定の `dictionaries` と `baseline` の項目をやめる。ドメイン辞書とベースラインは、ファイルがあれば読み、無ければ読まない。
- ドメイン辞書は1つのファイルだけにする。今は `dictionaries` に並べれば分けられるが、1つにまとめる。`layer` が `domain` でなければ辞書の誤りとする。
- 引数 `--config` は今のまま残す。ドメイン辞書とベースラインは、指定した設定ファイルと同じフォルダの `.yogolint/` から読む。
- `.yogolint-baseline.json` があるか、設定に `dictionaries` か `baseline` が残っていれば、上の表の移し方を示して終了コード 2 にする。黙って既定値で検査しない。
- 言語サーバーが監視するファイルは、今の全ての `*.toml` から、`yogolint.toml`・`.yogolint/baseline.json`・`.yogolint/dicts/domain.toml` だけに絞れる。

これに伴う変更:

- VSCode 拡張が起動する条件(今は `workspaceContains:**/yogolint.toml`)に、`.yogolint/` フォルダを加える。
- このリポジトリ自身の `dicts/domain.toml` も移し、`yogolint.toml` から `dictionaries` を消す。
- `.` で始まる `.yogolint/` フォルダは、macOS の Finder や `ls` で既定では見えない。ドメイン辞書とベースラインの場所と、リポジトリにコミットする物を README.md の初めに書く。
- README.md と拡張の README の設定・ベースライン・辞書の説明は、今の版の動きで書いてある。この変更と同じ版で書き直す。
- 0.7.0 と 0.8.0 では、辞書とベースラインの置き場所が違い、辞書の項目名も変わる(A1)。拡張は自動で更新されるので、CI の CLI だけが古いまま残りうる。0.7.0 は `.yogolint/` フォルダを知らないので、エラーにならず、ドメイン辞書とベースライン無しで検査する。両方を同時に上げるよう、CHANGELOG.md に書く。

### A3. 辞書を書き出すコマンド

2026年12月24日に決定:

- 検査に使う標準辞書は、いつも実行ファイルに内蔵した物とする。標準辞書を層ごと差し替える機能は 1.0.0 ではやめ、将来の拡張(C10)とする。
- `yogolint dicts export` は、標準辞書を参照用に、読み取り専用のファイルで `.yogolint/dicts/general/` フォルダに書き出す。yogolint は、書き出したファイルを読み込まない。

これに伴う変更:

- 出力先は、実行したフォルダではなく、根(A6 で見つけたフォルダ)の `.yogolint/dicts/general/` にする。根が見つからなければ、実行したフォルダの下に作る。
- 出力先を固定するので、引数 `--out` はやめる(2026年12月24日に決定)。必要になれば後から足せる。`--layer` は残す。
- 書き出した標準辞書は編集する物でないので、同じ名前のファイルがあれば上書きする。引数 `--force` はやめる(2026年12月24日に決定)。版を上げた後にもう一度実行すれば、参照用のファイルも新しくなる。読み取り専用のファイルも上書きできるようにする。
- ファイル名は層の名前にそろえる。`general-verbs.toml` は `verbs.toml`、`general-nouns.toml` は `nouns.toml` に変え、他の4つは今のまま。埋め込みの元のファイル(`crates/yogolint-core/dicts/`)の名前も合わせる。
- 利用者の `domain.toml` とフォルダが分かれるので、書き出しで上書きするおそれは無い。
- ファイルの先頭のコメントを「参照用。yogolint はこのファイルを読み込まない。語を足す・変えるには `.yogolint/dicts/domain.toml` に書く」という内容に改める。読み取り専用の印は git にコミットして取り出すと消えるので、編集しても効かないことをコメントでも伝える。yogolint の版は今のとおり書く。
- 書き出した標準辞書は、いつでも作り直せるのでコミットしなくてよい。english 層だけで約 1.2 MB ある。コミットしない利用者のために、`.gitignore` の書き方を README.md に載せる:

  ```text
  .yogolint/dicts/general/
  ```

- 中核の `Dictionary::load` から、同じ層の埋め込みの辞書を使わない処理を除く。
- 標準辞書の層のファイルを `dictionaries` に書いている利用者には、変えた項目だけを `.yogolint/dicts/domain.toml` に写すよう、エラーの文と CHANGELOG.md で示す。
- 設定の `builtin-dictionaries` で層を外す機能は残す。

差し替えをやめて、できなくなること: 標準の禁止パターンを1つだけ外す、標準の語から品詞を1つだけ除く。他は、ドメイン辞書・`ignore-words`・`builtin-dictionaries` でできる(禁止語の書き換えには A7 が要る)。

`yogolint words` の下書き:

- `yogolint words --format toml` は今のまま標準出力に出す。改めるのは README.md の手順で、使用中の辞書ではなく別のファイル(`domain-draft.toml` など)に書き出し、確かめた項目を `.yogolint/dicts/domain.toml` に写すようにする。
- 使用中の辞書へ直にリダイレクトすると、シェルが先にファイルを空にし、yogolint は空の辞書を読んで止まる。登録済みの語は失われる。今も、`dictionaries` に書いた辞書で起きる(main ブランチで確かめた)。A2 の後は、辞書を初めて作るときにも起きるので、手順を先に改める。
- `words` が出すのは未知語だけなので、出力で辞書を上書きすると登録済みの語が消える。足すときは追記する。
- 辞書のファイルが空なら、今の「missing field `version`」ではなく、空であることと別のファイルに書き出す手順を示す。

### A4. 重なる項目と使っていない項目

1.0.0 の後に項目を消すと互換が壊れるので、先に減らす。

- 設定の `ignore-paths` は、`files.rs` で `exclude` に足しているだけで、働きが同じ。`exclude` に一本化する。
- 辞書の `[[deny]]` の `pos` は、読み込むだけで使っていない。やめる。
- 辞書の `pair`(対語)も使っていないが、残す。対語の整合検査(C5)で使う見込みがあり、辞書を読む人の参考にもなる。

### A5. 1.0.0 から守る互換

| 対象 | 案 |
| --- | --- |
| 設定・辞書・ベースラインの書き方、置き場所、規則名 | 守る。項目を足すのはマイナー版、消す・意味を変えるのはメジャー版 |
| コマンドと引数、終了コード、JSON・SARIF の出力の項目 | 守る |
| VSCode の設定名 `yogolint.enable`・`yogolint.path` とコマンドの ID | 守る |
| 標準辞書の語、抽出と判定の改善 | 守らない。マイナー版で報告が増減しうる(2026年12月24日に決定)。CI で件数を固定したい利用者には、版の固定かベースラインを勧める |
| text 形式の報告と、文の言い回し | 守らない。機械で読むなら JSON を使う |
| `yogolint-core` の API | 守らない。CLI のための内部用のクレートなので。今の `crates/yogolint-core/README.md` は「0.x の間に予告なく変わる」と書いているので、1.0.0 の前に書き改める |
| 最低対応の Rust の版 | マイナー版で上げてよい |

yogolint は、知らない項目が設定や辞書にあれば誤りとして止まる。そのため、マイナー版で足した項目を使うと、それより古い版では読めない。この動きは、書き間違いを見つけるために変えず、文書に書く。CHANGELOG.md の先頭の「0.x の間は、設定・辞書の書き方や規則名が版ごとに変わりうる」も書き改める。

### A6. 親のフォルダをたどる

今は、リポジトリの下位のフォルダで `yogolint check` を実行すると、根の `yogolint.toml` を読まず、何も知らせずに既定値で検査する。登録済みの語も未知語として報告されることを、main ブランチで確かめた。VSCode で下位のフォルダを開いたときも、言語サーバーは開いたフォルダの設定だけを見る。

案: git が `.git` を探すのと同じく、親をたどり、`yogolint.toml` か `.yogolint/` フォルダが最初に見つかったフォルダを根とする。`yogolint dicts export` の出力先も、この根で決まる(A3)。後から変えると検査の結果が変わるので、A2 と同じ版で行う。

### A7. ドメイン辞書の禁止語を優先する

禁止語はドメイン辞書に `[[deny]]` を書いて足せる。しかし標準辞書に同じ禁止語があると標準辞書の項目が使われ、ドメイン辞書に書いた理由・候補・重大度は無視される(main ブランチで `manager` で確かめた)。このため、標準辞書の禁止語を1つ書き換えるだけでも、deny 層を丸ごと差し替えなければならず、その層には標準辞書の更新が届かなくなる。

案: 同じ禁止語なら、ドメイン辞書の項目を使う。避ける同義語(`avoid`)は、同じ語が両方の `avoid` にあれば、今もドメイン辞書の言い換え先が使われる。「禁止は許可より優先」の原則は変えない。変えると検査の結果が変わるので、1.0.0 の前に行う。

標準辞書を層ごと差し替える機能をやめる(A3)ので、標準の禁止語を書き換える方法はこれだけになる。A3 と必ず同じ版で行う。

### B1〜B5. VSCode 拡張だけで使えるようにする

VSIX には実行ファイルを同梱しているので、拡張だけを入れた利用者も検査はできる。足りないのは、CLI のコマンドに当たる操作である。

| CLI の働き | 今の拡張 | 案 |
| --- | --- | --- |
| `check` | 開いている文書だけ | B2。コマンド「ワークスペースを検査」で全てのファイルを検査する |
| `words` | 無い | B1 と B3 |
| `baseline` | 記録した報告を情報として出すだけ | B4 |
| `dicts export` | 無い | B5 |
| 設定ファイルを作る | 無い(CLI にも無い) | B5 |
| `check` の `--diff`・`--max-warnings`・`--format json`・`--format sarif`、終了コード | 無い | 加えない。CI のための機能なので CLI に残す |

- 優先するのは B1。未知語を見つけたその場で辞書に加えられ、用語辞書を育てる作業に直接効く。次が B2 と B3。
- B1 の動き: 波線のクイックフィックスで「shukka を名詞としてドメイン辞書に加える」を選ぶと、`.yogolint/dicts/domain.toml` の末尾に項目を足し、保存して検査し直す。ファイルが無ければ作る。`description` は空にし、カーソルをそこへ移して書き込みを促す。品詞は名詞・動詞・形容詞から選べるようにする。
- 項目は末尾に足すだけにし、利用者が書いたコメントや並びを変えない。`[numbers]` の表の後ろに `[[terms]]` を足しても読めることを、main ブランチで確かめた。
- 作る場所: 検査・集計・記録は言語サーバーに置き、拡張はコマンドと画面だけを持つ。拡張から CLI を別に起動する案は、設定と型名を毎回読み直すので採らない。
- 「## VSCode連携(「問題」パネルへの報告)」の節の「ワークスペース全体の検査はCLIに任せ、言語サーバーは開いている文書だけを扱う」という決定を改めることになる。常に全体を検査すると大きなリポジトリで重いので、コマンドを実行したときだけにする。
- 規則の一覧を見せる機能は加えない(2026年12月22日に却下)。

B1 は 2026年12月26日に作った。

- 言語サーバーは `textDocument/codeAction` に、未知語1つにつき品詞の数だけ(名詞・動詞・形容詞)クイックフィックスを返す。項目の文と辞書の場所を、クライアントのコマンド `yogolint.addTerm` の引数に入れる
- 書き込み・保存・カーソルの移動は拡張が行う(`editors/vscode/src/dictionary.ts`)。言語サーバーがファイルに直接書くと、エディタで編集中の辞書と食い違うため。保存していない変更があれば、その末尾に加えて一緒に保存する
- コマンドを持つクライアントだけに出す。`initialize` の `initializationOptions.addTermCommand` が true でなければ、`codeActionProvider` を宣言しない
- 辞書の場所は、エディタが使うパスで返す。シンボリックリンクをたどった後のパスを返すと、エディタが同じ辞書を別の文書として開く
- 辞書を保存したら、拡張からも言語サーバーに知らせる。Linux の VS Code は、`.yogolint/` フォルダと辞書を続けて作ると検知しないことがあるため(suzukimitsuru/yogolint#39)。監視の通知と重なるので、読み直しは 100ms まとめる
- 対象は `unknown-word` だけ。`compound-word` には出さない

B2 は 2026年12月26日に作った。

- 拡張のコマンド `yogolint.checkWorkspace`(「yogolint: ワークスペースを検査」)が、言語サーバーに要求 `yogolint/checkWorkspace` を送る。言語サーバーは設定・辞書とファイルを読み直して検査し、件数の要約(CLI の `check` と同じ文)を返す
- 開いている文書は、保存前の内容で検査して数える。閉じた文書は、保存してある内容の報告に替える
- 一度頼まれたら、設定・辞書・ベースラインが変わるたびに全てのファイルを検査し直す。辞書に加えた語の報告が、開いていないファイルに残らないようにするため。型名を集めるために全てのファイルを読み直しているので、増える時間は少ない
- 開いていないファイルの変更は監視しない。もう一度コマンドを実行すれば読み直し、消したファイルの報告も消す
- フォルダが重なっていれば、最も深いフォルダの設定で検査する(開いた文書と同じ)
- 検査の間は、他の要求に答えない(同期型のため)。typeorm(3,625 ファイル、報告 9,032 件)で約3秒、CLI の `check` とほぼ同じ
- ベースラインの照合で、報告1件ごとにファイルの実際のパスを問い合わせていたのを、ファイルごとに1回にした。typeorm の全報告を記録したとき、ワークスペースの検査は 10.9 秒から 3.6 秒、CLI の `check` は 5.1 秒から 2.9 秒になった

B3 は 2026年12月26日に作った。

- 拡張のコマンド `yogolint.listUnknownWords`(「yogolint: 未知語を一覧して辞書に加える」)が、言語サーバーに要求 `yogolint/unknownWords` を送る。言語サーバーは設定・辞書とファイルを読み直し、未知語を出現回数の多い順に返す。「問題」パネルの報告は変えない
- 拡張は一覧(クイックピック)を出し、語と品詞を選ぶと、B1 と同じ `yogolint.addTerm` の処理で辞書に加える。説明を書いてもらうため、1回に加えるのは1語にする
- 語ごとに、件数・最初に見つかった識別子・その場所を示す。例の場所を開くボタンも置く。略語や誤字を辞書に加えず、名前を直せるようにするため
- 開いている文書は、保存前の内容で数える。フォルダごとにドメイン辞書が違えば、辞書ごとに分けて数える
- CLI の `yogolint words` は連結語(`compound-word`)も数えるが、こちらは未知語だけにする(B1 と同じ)。ベースラインに記録した報告は、どちらも数える

B4 の結果は、次の「B4・B8. ベースラインの記録し直し」の節にある。

B5 は 2026年12月26日に作った。

- コマンド `yogolint.createFiles`(「yogolint: 設定とドメイン辞書を作る」)は、`yogolint.toml` と `.yogolint/dicts/domain.toml` のうち無い物だけを作り、両方を開く。既にあるファイルは変えない
- 設定のひな形は、項目を全てコメントにする。既定値のまま始められ、既定値を変えた版に上げても、ひな形に書いた古い値が残らない。ひな形が読めることと、書いてある値が既定値と同じことをテストで確かめる
- コマンド `yogolint.exportDictionaries`(「yogolint: 標準辞書を書き出す(参照用)」)は、CLI の `yogolint dicts export` と同じファイルを書き出す。処理は `scaffold.rs` で共有する
- 場所は CLI と同じ根(A6)。親のフォルダに `yogolint.toml` か `.yogolint/` があれば、そこに作る。フォルダが2つ以上あれば、どれにするかを選んでもらう
- 言語サーバーへの要求は `yogolint/createFiles` と `yogolint/exportDictionaries`。設定が読めない状態でも答える
- CLI に設定を作るコマンドは足していない(計画の B5 は拡張だけ)

### B4・B8. ベースラインの記録し直し

`yogolint baseline` は、その時点の報告を全て記録する。名前を直した後に記録し直すと、まだ直していない新しい違反も記録され、以後は報告されない。3件を記録した後で違反を1つ足して記録し直すと、何も知らせずに4件になることを確かめた。README.md には「先に直しておく」と注意を書いたが、注意に頼らず防げるようにする。

- B8: `yogolint baseline --prune` は、もう報告されない記録だけを除き、新しい報告を加えない。日常の更新はこれを使い、引数の無い `yogolint baseline` は初めて導入するときに使う
- B4: VSCode ではボタン1つで記録できてしまうので、除く件数と新しく加える件数を示し、「直した分だけ除く」を先に選べるようにする

B8 は 2026年12月26日に作った。

- 設定の対象を全て検査し、記録と突き合わせて残った分だけを書き直す。消したファイルや、`exclude` に加えたファイルの記録も除く
- 記録に無い報告があれば、件数を知らせるだけで加えない。終了コードは 0
- ベースラインのファイルが無ければ、作らずに終了コード 2 で止まる
- `check` が「もう報告されない」と知らせるときの案内も、`yogolint baseline --prune` に変えた

B4 は 2026年12月26日に作った。

- 拡張のコマンド `yogolint.recordBaseline`(「yogolint: ベースラインを記録する」)が、言語サーバーに要求 `yogolint/baselineChanges` を送り、除く件数(もう報告されない記録)と加える件数(記録に無い報告)を受け取る。この段階では書かない
- ベースラインがあれば、「直した分だけ除く」「今の報告を全て記録し直す」の順に、件数を添えて選んでもらう。新しい報告を加えるときは、件数を確認のダイアログで確かめてもらう
- 確かめた件数を添えて、要求 `yogolint/recordBaseline` を送る。その間に報告が変わって件数が違っていれば、書かずに知らせる
- 保存前の内容ではなく、保存してあるファイルから作る。CLI の `yogolint baseline` と同じ内容になる。書いた後は、開いている文書を検査し直す
- フォルダごとにベースラインが違えば、どれに記録するかを選んでもらう

### B6. 文書の書き直し

ベースラインと `yogolint dicts export` の説明は、README.md に加えた(2026年12月24日)。残りは次のとおり。

- README.md の冒頭の「0.1.0 は第1段階の版」のような版ごとの経緯を CHANGELOG.md に任せ、今できることを書く
- 数字込みの語をドメイン辞書に登録する方法を書く
- 拡張の README から、ベースラインと標準辞書の説明へ案内する
- README.md の見出し「## 規則」は変えない。言語サーバーと SARIF の報告が、この見出しへの URL を持っている。変えると、公開済みの版からのリンクが切れる
- 仕様書の「## 設定・CLI・出力」などに残る、まだ無い `build-dict` や、今と違う例を直す

2026年12月26日に書き直した。

- README.md は、動作の例のすぐ後に「## VSCode で始める」を置き、「## コマンドラインで使う」をその後にした。ファイルの置き場所・ドメイン辞書・ベースラインの節は、どちらの使い方でも読む物として続ける
- 拡張の README は「## 始め方」で、入れてから共有するまでの5つの手順を示し、詳しい使い方の節へつなぐ
- 数字を含む語の登録は、README.md の「### 数字を含む語を登録する」に書いた。数字ごと `word` に書く方法と、`[numbers]` の表に書く方法がある
- 他の文書やプログラムが URL で指す見出し(「## 規則」「## 設定 `yogolint.toml`」など)は変えていない
- この仕様書では、`build-dict` の記述を将来の拡張とし、text 出力の例を実際の出力に替えた

### B7. 公開前の確認

- 計測に使った 18 のリポジトリを 0.7.0 と新しい版で検査し、増えた報告と減った報告を全て説明できるようにする
- VSCode 拡張のテストは、CI で ubuntu だけで動かしていた。拡張を主な入口にするので、macOS と Windows でも動かす。2026年12月26日に CI のジョブ `vscode extension` を3つの OS に広げ、どれでも通ることを確かめた。Marketplace の拡張ではなく、リポジトリのコードからビルドした言語サーバーと拡張を使うので、公開する前に確かめられる

#### 0.8.0 の比較の結果

2026年12月26日、18 のリポジトリ(版とコミットは、計測の各節の表と同じ)を、0.7.0(タグ `v0.7.0`)・A1〜A7 の前の main ブランチ・A1〜A7 を実装した版で検査し、報告を1件ずつ(ファイル・位置・識別子・規則・語・重大度・文・置換候補)比べた。black・pydantic は、前の計測と同じフォルダを `exclude` で外した。

| 比べた物 | 結果 |
| --- | --- |
| 標準辞書だけ。main ブランチ → 新しい版 | 105,502 件のまま。**差は 0 件** |
| 標準辞書だけ。0.7.0 → 新しい版 | 105,817 件 → 105,502 件。325 件減って 10 件増えた |
| 同じドメイン辞書(`yogolint words` の下書き)を前と新しい書き方で付ける。main ブランチ → 新しい版 | 差は 0 件 |
| main ブランチの版で記録したベースラインを `.yogolint/baseline.json` に移す | 記録した報告は全て除かれ、残り 0 件。記録し直しても同じ内容のファイルになる |
| ドメイン辞書に `[[deny]]` の `manager`(error)と `util`(info)を書く。main ブランチ → 新しい版 | 207 件が替わった。203 件は、理由と重大度がドメイン辞書の物になった(A7 の狙いどおり)。4 件は `misc` で、禁止語から未知語になった |

- 件数が前の計測(103,864 件 → 103,560 件)より多いのは、pydantic の Rust のファイル(pydantic-core)も数えたため。pydantic を Python だけにすると、同じ 103,864 件 → 103,560 件になる
- 0.7.0 との差は、全て未公開だった辞書の変更(製品名・規格名の語と、`[numbers]` の表)による。A1〜A7 による差は無い
- 減った 325 件: 連番 134 件(版 `JAVA_9`・`ResponseV2` など 72 件、規格名・型名 `ipv4`・`ES256`・`int64` など 62 件)、版の短い語 `v` 126 件、数字と切り離されていた語の未知語・短い語・禁止語 63 件(ipv・pv・mp・woff・int など)、下の増えた報告と入れ替わった 2 件
- 増えた 10 件: 連番のエラーに隠れていた未知語 8 件(`PydanticDeprecatedSince20` などの pydantic 7 件、gson の inet 1 件)と、入れ替わった 2 件(typeorm の `uint8ArrayToHex` は語が uint から uint8 に、commons-lang の `ISO8859_1_UNESCAPE` は同じ語の報告の内容が替わった)
- `misc` は標準の `util` の異表記。同じ禁止語をドメイン辞書に書くと、標準の項目は `avoid` も含めて使わないので、項目を丸ごと写す(README.md の「標準辞書を見る・変える」に書いた)

#### 0.9.0 の比較の結果

2026年12月26日、同じ 18 のリポジトリ(同じコミット)を、0.8.0(タグ `v0.8.0`)と B1〜B11 を実装した版(B10 を除く)で検査し、報告を1件ずつ(JSON の全ての項目)比べた。設定ファイルは置かず、既定値で検査した。

| 比べた物 | 結果 |
| --- | --- |
| 標準辞書だけ | 110,659 件 → 102,939 件。7,720 件減り、増えた報告は 0 件 |
| 同じドメイン辞書(0.8.0 の `yogolint words` の下書き)を付ける | 75,373 件 → 67,653 件。7,720 件減り、増えた報告は 0 件 |
| 0.8.0 で記録したベースラインで、新しい版を検査する | 18 のリポジトリの全てで、残りは 0 件 |

- 減った 7,720 件は、全て1文字の名前の `short-word`。B11(使う範囲が狭ければ報告しない)による。ほかの規則の報告は、1件も変わらない
- 0.8.0 の件数が前の比較(105,502 件)と違う理由は2つある。今回は black・pydantic のフォルダを `exclude` で外していない(5,209 件多い)。前の比較の後、0.8.0 の公開までに標準辞書を直した(52 件少ない)

### B9. 後から加えたフォルダ

言語サーバーは、ワークスペースのフォルダの一覧を起動時にだけ受け取り、後の変更の通知(`workspace/didChangeWorkspaceFolders`)を扱っていない(コードで確かめた。VSCode では試していない)。後から加えたフォルダの文書は、再起動するまで検査されないはずである。

2026年12月26日に直した。`workspace/didChangeWorkspaceFolders` を受けて、加えたフォルダの設定・辞書を読み、外したフォルダの文書の報告を消す。VSCode の中で動くテスト(`editors/vscode/src/test/folders.test.ts`)を足し、0.8.0 の言語サーバーでは加えたフォルダの文書に報告が出ず、直した版では出ることを確かめた。

### B10. 自分自身の報告

yogolint を自分のコードに掛けると、エラー 0 件、警告 38 件、情報 161 件になる。警告の多くは、`check` を `validate` に言い換える報告と、1文字の引数名である。用語辞書を育てる手本として、名前を直すか、ドメイン辞書に登録するか、ベースラインに記録するかを1件ずつ決める。標準辞書の側を直すべき報告(検査ツールの `check` など)が見つかれば、0.8.0 より前に直す。

#### 標準辞書と判定に関わる直し(0.8.0)

2026年12月26日、報告 204 件(警告 38 件、情報 166 件)を見て、標準辞書か判定の側を直すべき物を次の4つと決めた。残りは名前の側の問題で、0.9.0 で扱う。

| 直す物 | 理由 | 18 のリポジトリでの増減 |
| --- | --- | --- |
| ドメイン辞書に登録した語を、標準辞書の避ける同義語より優先する | `check` を登録しても「check → validate を使う」が消えなかった。「辞書形式」の節の「次にdomainが優先する」と食い違う | 0 件(ドメイン辞書が無ければ変わらない) |
| `check` をこのリポジトリのドメイン辞書に登録する。標準辞書は変えない | 18 のリポジトリの 320 件を機械的に分けると、約半分(162 件)は不正なら失敗する関数で、validate への言い換えが合う。検査ツールの `check` は業務の用語 | 0 件 |
| general を禁止語 common の異表記から外す | `general_path`・`testGeneralMapField` のように「一般の」の意味が大半で、「雑多な共有物の置き場になる」に合わない | 35 件減、5 件増(`general_` で始まる Python の関数を、先頭が動詞でないと報告する) |
| tech 層に crlf、nouns 層に diagnostic を足す | crlf は ripgrep・black の両方に出る。diagnostic は形容詞しか無かった | crlf 22 件減 |

4つを入れて、18 のリポジトリの報告(標準辞書だけ、`exclude` なし)は 110,711 件から 110,659 件に、このリポジトリ自身の警告は 38 件から 28 件になった。

#### 名前の側の整理(0.9.0)

2026年12月26日、残っていた報告 219 件(警告 8 件、情報 211 件)を1件ずつ見て、0 件にした。ベースラインには記録していない。

| 決め方 | 物 | 理由 |
| --- | --- | --- |
| 名前を直す | 約 140 個。`base_dir` → `root`、`item` → `file_finding`、`base`(原形)→ `lemma`、`allowed` → `allowed_words`、`previous` → `previous_line` など | 報告のとおり、何を指すかが名前から分からなかった |
| ドメイン辞書に登録する | `pos`・`params`・`include`・`exclude`。`deny`・`allow`・`avoid`・`suggest` には名詞を足した | 設定・辞書・LSP の仕様の項目名と同じ語。名前だけ変えると対応が分からなくなる |
| 設定で認める | 定数名の末尾語に形容詞・限定詞・代名詞(`[rules.constant-last-word-part-of-speech]`) | 列挙子は型の名前と続けて読む(`Position::Last`、`Severity::None`) |
| 抑止コメントを書く | `Severity::Info`、JSON の出力の項目 `infos` | 重大度の名前で、「情報」という雑音語ではない。禁止語なので、辞書に登録しても報告は消えない |

- 名前の変更は rust-analyzer で参照ごと行った。設定・辞書・JSON の出力・言語サーバーの要求の項目名は変えていない
- 18 のリポジトリの報告(JSON の出力)は、整理の前と1バイトも違わない

### B11. 使う範囲の狭い1文字の名前

`|m| line.len() > m` のように、名前を使う所が宣言のすぐ近くに全て見えていれば、1文字でも意味を取り違えにくい。クロージャの引数とローカル変数は、**宣言した行から最後に使う行までが3行以内**なら `short-word` で報告しない。

2026年12月26日、試作した版で 18 のリポジトリを測った。名前全体が1文字の報告は 20,192 件。

| 名前の種類 | 件数 | 最後の使用まで1行 | 3行以内 | 10行以内 |
| --- | --- | --- | --- | --- |
| ローカル変数 | 9,606 | 1,556 | 4,447 | 7,622 |
| クロージャの引数 | 4,941 | 3,200 | 4,340 | 4,795 |
| 関数の引数 | 3,606 | 670 | 2,352 | 3,178 |
| フィールド・型・関数・大域の名前など | 2,039 | — | — | — |

- 設定に `short-name-max-lines`(既定は 3)を足す。`0` なら全て報告する。`allow-single-letter` は、範囲に関係なく許す文字として残す
- 行数は、有効範囲の終わりでなく、最後に使う行までを数える。閉じ括弧の位置で変わらないようにするため
- 関数の引数は、呼び出す側にも見えるので対象にしない。フィールド・型・関数・大域の名前と、複数の語の中の1文字(`get_v`)も、今までどおり報告する
- Python のクラスの属性は、外から見えるので対象にしない。上の表ではローカル変数に数えているので、減る件数は 8,787 件(4,447 件 + 4,340 件)より少なくなる
- 報告が減るだけで、設定の互換は壊れない(A5)

2026年12月26日に作った。18 のリポジトリの報告(標準辞書だけ、`exclude` なし)は 110,659 件から 102,939 件になった。減った 7,720 件は全て、名前全体が1文字の `short-word`(20,192 件 → 12,472 件)で、増えた報告は無い。

- 試作の見込み(8,787 件)のうち 1,077 件は、範囲が狭くても報告する。838 件は Python のクラスの属性。残りは主に、Python のインスタンス属性(`self.b = b`)、TypeScript の名前を付けて定義した関数(`const handler = (c) => {}`)の引数と、型の中の名前(`{ a: string }`)で、どれも外から見える
- Python は、`if`・`for`・`except` などのブロックごとの有効範囲を持たないので、囲む関数の全体で最後に使う行を数える。離れた2つの `except ... as e` があれば報告する
- 内側で同じ名前を宣言し直した所も、使う所に数える。行数は実際より多くなることがある
- Rust の書式の文字列の中の名前(`println!("{a}")`)も、使う所に数える

### C8. 抽出していない構文

同じ束縛でも、`let (a, b)` の名前は検査し、`if let Some(x)`・`match` の腕の名前は検査しない。TypeScript では、引数の分割代入(`function f({ id })`)とオブジェクトリテラルのキーを検査しない。意図した物か、抜けかを決めて理由を書く。検査を足すと報告が増えるが、A5 でマイナー版での増加を許すと決めたので、1.0.0 の後でよい。

### 決めたこと

- [x] B10: 標準辞書と判定に関わる直しを 0.8.0 に入れる(2026年12月26日)
- [x] B11: 1文字の名前を、使う範囲が狭ければ報告しない。0.9.0 で実装する(2026年12月26日)
- [x] A1〜A7 と B1〜B10 を全て正式版に含める(2026年12月24日)
- [x] A1: 辞書の項目 `ja` と `definition` を `description` の1つにまとめる(2026年12月24日)
- [x] A2: 根の `yogolint.toml` と `.yogolint/` フォルダ(`baseline.json` と `dicts/`)の構造にする(2026年12月24日)
- [x] A3: `yogolint dicts export` は、参照用の読み取り専用のファイルを `.yogolint/dicts/general/` フォルダに書き出す。yogolint は読み込まず、内蔵の標準辞書を使う(2026年12月24日)
- [x] A2: yogolint が読む辞書ファイルは `.yogolint/dicts/domain.toml` の1つだけにする(2026年12月24日)
- [x] A3・C10: 標準辞書を層ごと差し替える機能は 1.0.0 でやめ、将来の拡張とする(2026年12月24日)
- [x] A3: `yogolint dicts export` の引数 `--out` と `--force` をやめる(2026年12月24日)
- [x] A5: 標準辞書や判定の改善で報告が増えることを、マイナー版で許す(2026年12月24日)

### 0.9.0 の試用で見つかった問題

2026年12月27日、0.9.0 の CLI を、計測に使ったことの無い 8 つのリポジトリ(bat・serde・zod・nest・httpx・pytest・junit-framework・javapoet)と、意地悪な入力 55 種類で試した。異常終了は 0 件だった。誤検出率(標準辞書＋ドメイン辞書。報告から 40 件ずつ抜き出して判定した目安)は 0〜18% だった。

直したこと:

| 問題 | 直し方 |
| --- | --- |
| マージの衝突の印が残ったファイルなど、構文木が大きく壊れると、何も知らせずに 0 件になる | 定義を読めなかった最初の行の範囲を `syntax-error` で知らせる。文の一部だけのエラーは、周りの定義を読めるので知らせない |
| `.gitignore` が無いと、`node_modules` やビルドの生成物まで検査する | 名前と、隣や中の印のファイルで見分けて除く。`target`・`build` は普通の名前でもあるので、ビルドの設定ファイルが隣にあるときだけ除く |
| ドメイン辞書の書き間違い(無い品詞、空の語、英数字以外を含む語、語の重複)を、黙って読み込む | 全て挙げて、終了コード 2 で止まる |
| 消したファイルのベースラインの記録を、`check` が知らせない | もう報告されない件数に数える |
| vs・pre が未知語になる(8 つのリポジトリで 168 件) | tech 層に足す。4 文字未満なので、連結語の部品にはしない(preload を pre / load と分けない) |

直した版と 0.9.0 を、26 のリポジトリ(これまでの 18 と新しい 8)で比べた。減った 264 件は、vs・pre の 262 件と、commons-lang の 2 件。増えた 12 件は全て `syntax-error` のお知らせ。所要時間は変わらなかった。

commons-lang の 2 件は、tree-sitter を 0.27.3 に上げたため、NUL などの制御文字を含む長い文字列のあるテスト(`ClassUtilsOssFuzzTest.java`)を読めなくなった分。読めなかったことは `syntax-error` で知らせる。

## 未決事項と今後の拡張

最小構成では型情報と対語の整合を扱わない。次の6点を決めれば実装を始められる。

- [x] 正式名を確定する(yogolint に決定)(実装言語は Rust に決定済み)
- [ ] 型情報が要る検査(真偽値の変数に is / has を求める)を、言語サーバー連携で追加するか
- [ ] 対語の整合検査(同じクラスに open があって close が無いなど)を入れるか
- [x] ドメイン辞書の初版を `yogolint words` の未知語一覧から作る手順を決める(`yogolint words --format toml` の下書きから略語・誤字の行を消し、品詞と訳語を確かめる。2026年12月1日)
- [ ] 日本語用語(ja欄)と識別子の対応表を出力し、仕様書の用語集と照合するか
- [ ] クイックフィックス(置換候補での名前変更)を言語サーバーに加えるか

## 出典

- [cspell(npm)](https://npmjs.com/package/cspell) — 分割方式、辞書の使い方
- [Spiral: splitters for identifiers](https://www.theoj.org/joss-papers/joss.00653/10.21105.joss.00653.pdf) — 連結語の分割
- [Vale Vocabularies](https://vale.sh/docs/keys/vocab) — accept / reject 形式
- [Approved Verbs for PowerShell Commands](https://learn.microsoft.com/powershell/scripting/developer/cmdlet/approved-verbs-for-windows-powershell-commands) — 動詞と同義語の扱い
- [SSW: Avoid generic names](https://www.ssw.com.au/rules/avoid-generic-names) — manager / helper / data / info
- [Clean Code: Meaningful Names](https://gpcoder.gitbook.io/clean-code/the-key-principles-of-clean-code/meaningful-names) — 雑音語
- [Dialpad inclusive language](https://www.github.com/dialpad/inclusive-language) — 配慮語の置換表
- [Inclusive Naming Initiative Tier 1](https://inclusivenaming.org/word-lists/tier-1/inclusive-naming-word-lists-v1.0) — 配慮語の理由
- [typescript-eslint naming-convention](https://typescript-eslint.io/rules/naming-convention/) — 前段の命名規則lint

* [web-tree-sitter README](https://unpkg.com/web-tree-sitter@0.25.6/README.md) — WASMとネイティブ束縛の速度差
* [ast-grep 開発ガイド](https://ast-grep.github.io/contributing/development.html) — Rust中核とNode束縛の先例
* [ast-grep VSCode](https://www.github.com/ast-grep/ast-grep-vscode) — LSPクライアントとしての拡張
* [vscode-terraform PR #905](https://github.com/hashicorp/vscode-terraform/pull/905) — プラットフォーム別VSIXでのバイナリ同梱
* [termlint(PyPI)](https://pypi.org/project/termlint/) — 同名の文章向け用語lint
* [Lint (software)](https://www.wikipedia.com/wiki/Linting) — lint の語源

## 参考にした物

yogolint の機能やコードを作るときに参考にした物を、何をどこに使ったかと一緒に挙げる(2026年12月23日に整理)。情報の出所は、前の「出典」の節にある。

### コード・データをそのまま使った物

| 参考にした物 | 参考にした機能・コード | yogolint で使った所 |
| --- | --- | --- |
| [tree-sitter](https://tree-sitter.github.io/tree-sitter/) と文法の crate(tree-sitter-rust・tree-sitter-typescript・tree-sitter-python・tree-sitter-java) | 構文解析器と、クエリ(S 式のパターン)で構文木から名前を捕まえる仕組み | `crates/yogolint-core/src/extract.rs` で全ての言語の構文解析に使う。各文法の crate をバイナリに静的リンクする |
| 文法に同梱の `tags.scm`(定義へ移動する機能のためのタグのクエリ) | `@definition.function`・`@definition.class` と `@name` を捕まえる書き方 | Rust・TypeScript は同梱の `TAGS_QUERY` をそのまま読み、足りない変数・引数・フィールドを自前の `queries/<言語>/names.scm` に同じ捕捉名で書き足した。捕捉名から種別(function・type・value・constant)を決める(「定義名の抽出」)。Python・Java は同梱の物が合わないので、同じ流儀で全てを `names.scm` に書いた |
| [ESDB](https://github.com/en-wl/wordlist)(English Speller Database、旧 SCOWL) | 綴り検査用の英単語の一覧と、語ごとの品詞・よく使われる度合い(大きさ)・米英の綴りの区別 | `tools/esdb-to-toml.py` で english 層の辞書(`crates/yogolint-core/dicts/english.toml`、約 7.9 万語)を作る。ESDB の品詞を yogolint の品詞に読み替える。著作権表示を辞書の先頭に残す |
| [lsp-server](https://crates.io/crates/lsp-server)・[lsp-types](https://crates.io/crates/lsp-types)(rust-analyzer の部品) | 標準入出力で LSP を話す同期型の部品と、LSP のメッセージの型 | `crates/yogolint-cli/src/lsp.rs` の言語サーバー(`yogolint lsp`)。tokio を使わず、同期型の中核をそのまま呼ぶ |
| [vscode-languageclient](https://www.npmjs.com/package/vscode-languageclient) | VS Code から言語サーバーを起動し、報告を「問題」パネルに出すクライアント | `editors/vscode/src/extension.ts`。拡張は言語サーバーを起動するだけにした |

### 機能の設計で参考にした物

| 参考にした物 | 参考にした機能・コード | yogolint で使った所 |
| --- | --- | --- |
| [cspell](https://npmjs.com/package/cspell) | 識別子を「区切り文字 → 大小文字の境界 → 数字」の順に分ける分割方式。1行1語で、先頭の `!` が禁止語の辞書形式 | 分割は `crates/yogolint-core/src/split.rs`(「単語分割」)。辞書の形式は `yogolint build-dict` が出す cspell 用の `.txt`(「辞書形式」)。コメント・文字列の綴りの検査は cspell に任せ、yogolint は定義名だけを見る |
| [Spiral](https://www.theoj.org/joss-papers/joss.00653/10.21105.joss.00653.pdf)(識別子の分割の研究) | 区切りの無い連結語(`savefileas`)の分割と、その限界 | 辞書に無い塊だけを、辞書を使った動的計画法で連結語として分解する(規則 `compound-word`)。完全な解法が無いので、誤分割はその語を辞書に登録して直す運用にした |
| [Vale の Vocabularies](https://vale.sh/docs/keys/vocab) | 用語を accept(許す語)と reject(禁止する語)の一覧で持つ形式 | 許可層(domain・verbs・nouns・abbrev)と禁止層(deny)に分けた辞書の層(「辞書形式」) |
| [PowerShell の承認動詞](https://learn.microsoft.com/powershell/scripting/developer/cmdlet/approved-verbs-for-windows-powershell-commands) | 動詞を決まった一覧に限り、同じ意味の別の動詞を使わせない考え方 | 汎用動詞辞書(付録A)の「避ける同義語」(retrieve → get など)と、規則 `avoided-word` |
| [SSW: Avoid generic names](https://www.ssw.com.au/rules/avoid-generic-names)・[Clean Code: Meaningful Names](https://gpcoder.gitbook.io/clean-code/the-key-principles-of-clean-code/meaningful-names) | manager・helper・data・info のような、意味の無い語・雑音語を避ける規則 | 禁止語辞書(付録B)の曖昧語と雑音語、規則 `denied-word` |
| [Dialpad inclusive language](https://www.github.com/dialpad/inclusive-language)・[Inclusive Naming Initiative Tier 1](https://inclusivenaming.org/word-lists/tier-1/inclusive-naming-word-lists-v1.0) | 配慮の要る語(master・slave など)と置換候補の表、禁止する理由 | 禁止語辞書(付録B)の配慮語の `suggest`(置換候補)と `reason`(理由) |
| 前段の命名規則lint([typescript-eslint naming-convention](https://typescript-eslint.io/rules/naming-convention/)・Ruff の pep8-naming・Checkstyle・revive・rustc の命名の警告) | 識別子の書式(camelCase・snake_case など)の検査 | 書式はこれらに任せ、yogolint は語彙だけを検査する範囲にした(「目的と範囲」) |
| [ESLint](https://eslint.org/) の抑止コメントと CLI(ESLint の利用者として慣れた物) | `eslint-disable-next-line` の抑止コメントと、警告の件数で失敗させる `--max-warnings` | 同じ形の `yogolint-disable-next-line`(語を書けばその語だけを抑止する)と `--max-warnings N`(「照合規則と重大度」) |
| [SARIF 2.1.0](https://docs.oasis-open.org/sarif/sarif/v2.1.0/sarif-v2.1.0.html) と GitHub のコードスキャン(`github/codeql-action/upload-sarif`) | 静的解析の結果の共通形式と、GitHub が SARIF を読む決まり(相対パスをリポジトリの根から解決する、`partialFingerprints` を行の内容から作る) | `crates/yogolint-cli/src/sarif.rs` の `--format sarif`(「SARIF 出力」)。`partialFingerprints` は出さず upload-sarif に任せる |
| [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) | `textDocument/publishDiagnostics`・`workspace/didChangeWatchedFiles` と、位置を UTF-16 の単位で数える決まり | 言語サーバーの報告と再検査の契機(「VSCode連携(「問題」パネルへの報告)」「言語サーバー」) |
| git の `merge-base` | 参照と HEAD の分岐点を求める仕組み | `crates/yogolint-cli/src/diff.rs` の `--diff <ref>`。分岐点から変えた行にある定義だけを報告する(「baseline と --diff」) |
| Rust のツールの設定(`Cargo.toml` の `rust-version`、`clippy.toml` の `avoid-breaking-exported-api`) | 設定の項目名を kebab-case で書く書き方 | `yogolint.toml` の項目名と規則名(「設定・CLI・出力」) |

### 言語ごとの命名の慣習で参考にした物

| 参考にした物 | 参考にした機能・コード | yogolint で使った所 |
| --- | --- | --- |
| [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/naming.html) の C-GETTER と変換の命名(`as_`・`to_`・`into_`) | getter を `get_` を付けずにフィールド名で書く慣習、変換の接頭辞 | Rust では関数名の先頭語の品詞を問わない(`extract.rs`)。from・as・into・with を述語接頭辞に加えた(「照合規則と重大度」) |
| Rust の標準ライブラリ(`Drop`・`Clone`・`Ordering::Acquire`/`Release`・原子操作の `store`・`io::Seek`・`fmt::Display`) | 標準辞書では避ける同義語に当たる語を、標準の用語として使う所 | Rust では drop・clone・acquire・release・store・seek・display の7語を許す(「照合規則と重大度」) |
| PEP 8 と pytest・unittest の決まり | 関数名の品詞を決めていないこと、`test` で始まる関数・`setUp`・`pytest_` のフック・組み込みのフィクスチャの名前 | Python の命名の慣習と、名前が外部で決まる定義を抽出しない条件(「Python」) |
| Effective Java の項目 68 と JDK の API(`size()`・`hashCode()`・`Comparable`・`Iterator.next()`・`AtomicInteger.incrementAndGet()`) | 属性を返すメソッドを名詞句で、インタフェースを形容詞で書く慣習 | Java では関数名の先頭語を検査せず、型名の末尾語に形容詞を許す。next を名詞、increment・decrement を動詞と名詞にした(「Java」) |
| IntelliJ・Error Prone | 未使用の警告を外す名前(`ignored`・`ignore`・`unused`) | Java でこれらの名前の変数・引数を抽出しない(`extract.rs`) |

### 構成・配り方で参考にした物

| 参考にした物 | 参考にした機能・コード | yogolint で使った所 |
| --- | --- | --- |
| [ast-grep](https://ast-grep.github.io/contributing/development.html)・[ast-grep の VSCode 拡張](https://www.github.com/ast-grep/ast-grep-vscode)・rust-analyzer | Rust の中核を CLI と言語サーバーから呼び、VSCode 拡張は LSP のクライアントだけにする構成 | `crates/yogolint-core`・`crates/yogolint-cli`・`editors/vscode` の3つに分けた構成(「実装言語の比較」「VSCode連携(「問題」パネルへの報告)」) |
| [web-tree-sitter の README](https://unpkg.com/web-tree-sitter@0.25.6/README.md) | WASM の文法はネイティブ束縛より遅いという注意書き | 実装言語を Node.js でなく Rust にした理由の1つ(「実装言語の比較」) |
| [vscode-terraform PR #905](https://github.com/hashicorp/vscode-terraform/pull/905) | OS・CPU ごとの VSIX(`vsce package --target`)に実行ファイルを同梱する配り方 | `.github/workflows/release.yml` が作る6つのプラットフォーム別 VSIX(「VSCode 拡張」) |
| crates.io と Visual Studio Marketplace の Trusted Publishing | GitHub Actions の OIDC のトークンで公開し、API トークンを置かない仕組み | `.github/workflows/release.yml`(crates.io)と `.github/workflows/marketplace.yml`(`vsce publish --oidc`) |
