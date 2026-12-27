# yogolint の検査と、検査しない物

2026年12月5日、feat/typescript ブランチ(PR #23、版 0.4.0 の次)の実装を元にまとめた。12月10日に、is・has の後ろの動詞の直しを反映した。根拠は `crates/yogolint-core/src/check.rs`・`extract.rs`・`queries/*/names.scm`・`dicts/*.toml`。設計の経緯は [yogolint_minimam_spec.md](yogolint_minimam_spec.md) にある。

## 検査の流れ

1. **抽出**: tree-sitter で定義名を取り出し、種別(function・type・value・constant)を決める。
2. **分割**: 区切り文字・大小文字の境界・数字で語に分ける(`parseJson` → parse / json)。
3. **識別子全体の検査**: 英字以外を含むか、禁止パターン(連番)に当たるか。
4. **1語ずつの判定**: 短い語 → 言語の標準の用語 → 禁止語 → 避ける同義語 → 許可層 → 連結語 → 未知語 の順に見て、最初に当たったもので決める。
5. **品詞と語順の検査**: 関数名の先頭語、型・値・定数の名前の末尾語の品詞と、関数名の語順。

## 検査の一覧

| 規則 | 検査すること | 既定の重大度 | 報告する例 |
| --- | --- | --- | --- |
| `denied-word` | 禁止語(下の表)と、その異表記 | 項目ごと | `OrderManager`、`userData`、`foo` |
| `denied-pattern` | 識別子全体が連番(`^[a-z]+_?\d+$`) | error | `value1`、`tmp_2` |
| `avoided-word` | 避ける同義語と、展開すべき略語。正規の語を提案する | 項目ごと(info か warning) | `retrieveOrder` → get、`cnt` → count |
| `unknown-word` | どの辞書にも無い語 | warning | `shukkaDate` の shukka |
| `compound-word` | 区切らずに書いた連結語 | warning | `filesize` → file / size |
| `short-word` | `min-word-length`(既定 2)未満の語 | warning | 関数の引数の `a`、`value_a` の a |
| `function-first-word-part-of-speech` | 関数名の先頭語の品詞 | warning | TypeScript の `userName()`(動詞・述語接頭辞で始まらない) |
| `type-last-word-part-of-speech` | 型名の末尾語の品詞(名詞) | info | `OrderProcess` |
| `value-last-word-part-of-speech` | 値(変数・フィールド・引数)の名前の末尾語の品詞(名詞・前置詞) | info | `let selected` |
| `constant-last-word-part-of-speech` | 定数名の末尾語の品詞(名詞) | info | `MAX_RETRY` |
| `function-noun-verb-order` | 名詞で始まり、後ろに動詞がある関数名 | warning | `user_delete` → `delete_user` |
| `non-ascii-identifier` | 英字以外を含む識別子(検査しなかったことを知らせる) | info | `合計` |
| `syntax-error` | 構文エラーのため検査しなかった定義の件数か、行の範囲 | info | — |

### 禁止語

`avoid` に書いた語は、その禁止語の異表記として同じ規則で報告する。

| 禁止語(異表記) | 位置 | 種別 | 重大度 | 理由 |
| --- | --- | --- | --- | --- |
| manager(mgr・management) | 末尾 | type | warning | 「管理するもの」以上の意味がない |
| helper(helpers) | どこでも | 全て | warning | 責務が散らばる |
| util(utils・utility・misc) | どこでも | 全て | warning | 雑多な関数の置き場になる |
| processor(processing) | どこでも | 全て | warning | 何を処理するか語らない |
| data | 末尾 | 全て | warning | 雑音語 |
| info(information) | どこでも | 全て | warning | 雑音語 |
| object(obj・thing・stuff) | どこでも | 全て | warning | 区別にならない |
| item | どこでも | 全て | info | 要素であること以外を語らない |
| base | どこでも | 全て | info | 継承関係を名前に持ち込む |
| common(shared・general) | どこでも | 全て | warning | 雑多な共有物の置き場になる |
| temp(tmp) | どこでも | 全て | warning | 何の一時値か語らない |
| flag | どこでも | 全て | warning | 何が真なのか語らない(既定では検査しない。下記) |
| do(process) | 先頭 | function | warning | 何をするか語らない |
| handle(on) | 先頭 | function | info | いつ呼ばれるかしか示さない |
| foo(bar・baz・qux・hoge・fuga・piyo) | どこでも | 全て | error | 意味のない仮名 |
| sub | 末尾 | 全て | info | 意味の多い略語 |
| klass(clazz) | どこでも | 全て | info | 予約語を避けた綴り換え |
| str(int・arr・sz・lp・psz) | 先頭 | 全て | warning | ハンガリアン記法 |
| whitelist・blacklist | どこでも | 全て | warning | 白=良・黒=悪の比喩 |
| master・slave | どこでも | 全て | warning | 奴隷制の比喩 |
| sanity | どこでも | 全て | info | 精神状態の比喩 |
| dummy | どこでも | 全て | info | 配慮語とする指針がある |

避ける同義語は、汎用動詞辞書(58 語に 55 個)と略語辞書(84 語に 51 個)に持つ。

### 品詞の規則が認める品詞(既定値)

| 規則 | Rust | TypeScript | Python | Java |
| --- | --- | --- | --- | --- |
| 関数名の先頭語 | 全ての品詞(実際は検査しない) | 動詞・述語接頭辞 | 動詞・述語接頭辞 | 全ての品詞(実際は検査しない) |
| 型名の末尾語 | 名詞 | 名詞 | 名詞 | 名詞・形容詞 |
| 値の名前の末尾語 | 名詞・前置詞 | 名詞・前置詞 | 名詞・前置詞 | 名詞・前置詞 |
| 定数名の末尾語 | 名詞 | 名詞 | 名詞 | 名詞 |

設定 `[rules.<規則>]` の `allow` で変えられる。

## 検査しない物と理由

述語接頭辞の例外(`isActive`)と同じように、決まった条件で検査を外している物を全て挙げる。

### 1. 抽出しない名前

#### 定義でない名前

| 対象 | 理由 |
| --- | --- |
| 参照箇所(呼び出し・外部ライブラリの名前)、コメント、文字列 | yogolint は定義だけを見る。綴りの検査は cspell に任せる |

#### 名前が外で決まる定義

この表の定義の名前は、呼ぶ側や基底の側で決まる。実装の側は参照に当たる。

| 言語 | 対象 | 理由 |
| --- | --- | --- |
| Rust | trait 実装(`impl Trait for X`)の中のメソッド・関連型・関連定数 | 名前は trait の側で決まる。trait の定義の側は検査する |
| TypeScript | `constructor` | 言語が決める名前 |
| TypeScript | `override` を付けたメンバー | 基底クラスが名前を決める |
| TypeScript | オブジェクトリテラルのメソッド(`{ activate() {} }`) | 受け取る側が名前を決める |
| TypeScript | `declare` の中 | 外部のライブラリや大域の宣言を書き写したもの |
| TypeScript | 多重定義のシグネチャとその引数 | 実装の側で 1 回だけ検査する |
| Python | 前後に `__` を付けた名前(`__init__`・`__all__`)と、前後に `_` を1つずつ付けた名前(`_repr_html_`・`_missing_`) | 言語・ライブラリが決める名前 |
| Python | メソッドの第1引数の `self`・`cls` | 言語の慣習の名前 |
| Python | `@override` を付けたメソッド | 基底クラスが名前を決める |
| Python | `@overload` を付けた多重定義のシグネチャとその引数 | 実装の側で 1 回だけ検査する |
| Python | unittest・pytest が名前で呼ぶ関数(`setUp`・`teardown_method`)と、`pytest_` で始まる pytest のフック(`pytest_configure`) | テストの枠組みが名前を決める |
| Python | pytest の組み込みのフィクスチャを受け取る引数(`monkeypatch`・`tmp_path`・`capsys` など 20 個) | pytest が名前を決める |
| Python | ファイルのように振る舞うクラスのメソッド(`io.IOBase` の `fileno`・`isatty`・`readline`・`seek` など 21 個)とその引数 | 呼ぶ側が名前を決める |
| Python | 演算子のメソッドの相手 `other`(`def __eq__(self, other)`) | データモデルの慣習の名前 |
| Python | 属性を同じ名前で取り出しただけの変数(`append = result.append`、`self.write = file.write`) | 名前は属性の側で決まる |
| Java | コンストラクタ | 名前はクラス名 |
| Java | `@Override` を付けたメソッド、無名クラスのメソッド(`new Runnable() { public void run() {} }`) | 基底クラス・インタフェースが名前を決める |
| Java | 入口の `static void main` | JVM が名前を決める |
| Java | 使わない例外の `ignored`・`ignore`・`expected`(`catch (IOException ignored)`)と、使わない変数・引数の `ignored`・`ignore`・`unused` | IntelliJ・Error Prone が未使用の警告を外す名前 |

#### 一部だけ抽出する分割代入

| 言語 | 対象 | 理由 |
| --- | --- | --- |
| TypeScript | 分割代入で取り出した名前(`const { id } = order`)。名前を変えたもの(`const { id: orderId } = order`)は検査する | 名前はオブジェクトの側で決まる |

#### 種別に入れていない構文

小さな例で確かめた。理由は記録されていない。

| 言語 | 対象 |
| --- | --- |
| Rust | モジュール(`mod`)、マクロ(`macro_rules!`)、型引数(`<T>`)、ライフタイム、ラベル |
| Rust | パターンの中の名前: `if let Some(x)`、`match` の腕、構造体のパターン(`let Wrapper { value: v }`) |
| TypeScript | 名前空間(`namespace`)、型引数、import の名前と別名、ラベル |
| TypeScript | オブジェクトリテラルのキー(`{ retryCount: 1 }`)、引数の分割代入(`function f({ id })`) |
| Python | import の名前と別名、`global`・`nonlocal`、クラスの属性への代入(`self.x` 以外の `obj.x = 1`)、辞書のキー、match 文のパターンの名前 |
| Java | パッケージ、import、型引数、ラベル、モジュール(`module-info.java`) |

`let (a, b)`・`for` の変数・クロージャの引数は検査する。Python のタプルの代入(`first, second = pair`)・`for` と内包表記の変数・`with ... as`・`except ... as`・`:=`・lambda の引数も検査する。Java の拡張 for の変数・try-with-resources の変数・`catch` の引数・lambda の引数・`instanceof` とレコードのパターンの名前も検査する。

#### 代入し直した名前

Python には宣言が無いので、同じ有効範囲(関数・lambda・クラス・モジュール)で同じ名前に代入し直したときは、最初の代入だけを検査する。インスタンス属性(`self.total = 0`)の有効範囲はクラス。

#### 構文エラーの中の定義

構文エラーの中の名前は、壊れた構文木から取るので正しくない。件数だけを `syntax-error` で知らせる。

構文木が大きく壊れると、名前を1つも取れない。次のどれかに当たれば、読めなかった最初の行の範囲を `syntax-error` で知らせる。

- マージの衝突の印(`<<<<<<< ` から `>>>>>>> `)の間から、定義を1つも読めなかった。
- 構文エラーが2行以上にわたり、その中から定義を読めなかった。
- ファイルから定義を1つも読めず、文全体が構文エラーになった。

文の一部だけの構文エラー(文法がまだ読めない `export type * from` など)は、周りの定義を検査できるので知らせない。

#### 検査しないファイル

- `.gitignore` に当たるファイル。
- 設定の `exclude` に当たるファイル。
- `languages` に無い言語のファイル。

これらは利用者が対象外と決めたもの。

- `node_modules`、`Cargo.toml`・`pom.xml` の隣の `target`、`build.gradle`・`build.gradle.kts` の隣の `build`、`CACHEDIR.TAG` か `pyvenv.cfg` があるディレクトリの中のファイル。

他人のコードやビルドの生成物で、名前を直せない。直に指定すれば検査する。

### 2. 識別子全体で外す物

| 条件 | 外す検査 | 理由 |
| --- | --- | --- |
| 英字以外を含む識別子 | 全て(`non-ascii-identifier` で知らせるだけ) | 英語の辞書で判定できない |
| 識別子全体が `ignore-words` にある | 全て | 利用者が許した語 |
| 識別子の数字が全て辞書の語の一部(`rgb8`・`u64`・`StaticAtomicU64`・`junit3`・`isIPv4`) | 連番(`denied-pattern`) | 数字込みの技術用語や、製品名・規格名と版が一続きの語で、連番ではない |
| 辞書の `[numbers]` の語のすぐ後ろの数字(`JAVA_9`・`PY36`・`ResponseV2`、ドメイン辞書に課題の接頭辞を書いたときの `testLang100`)。1文字の語(v)は前に別の語があるときだけ | 連番(`denied-pattern`)、短い語(`short-word`)など語の判定。語と数字の組は名詞とする | 版・課題番号で、連番ではない |

### 3. 語の判定で緩める物

| 条件 | 外す検査 | 理由 |
| --- | --- | --- |
| 語が `ignore-words` にある | 語彙と品詞の検査 | 利用者が許した語 |
| 1 文字の名前のクロージャの引数・ローカル変数で、宣言した行から最後に使う行までが `short-name-max-lines`(既定 3)以内 | 全ての規則 | 使う所が宣言の近くに全て見えていれば、意味を取り違えにくい |
| 1 文字の語が `allow-single-letter`(既定 i・j・k・n・x・y)にある | `short-word` と品詞 | ループの添字や座標の慣用 |
| Rust の関数名の先頭の `new` | 避ける同義語(new → create)と品詞 | Rust のコンストラクタの慣習 |
| Rust の標準の用語: drop・clone・acquire・release・store・seek・display と変化形 | 避ける同義語 | 標準ライブラリでは別の意味(Drop はデストラクタ、Ordering::Release など) |
| TypeScript の標準の用語: next | 品詞(辞書では形容詞だが、名詞として扱う) | ミドルウェアが次を呼ぶ関数の引数は `next` と書く(Express・Koa・Hono) |
| Java の標準の用語: next(名詞)、increment・decrement(動詞と名詞) | 品詞 | JDK の `Iterator.next()`・`AtomicInteger.incrementAndGet()` |
| Python の関数名の先頭の `decorator`・`wrapper`・`main` | 品詞 | デコレーターの中で包む関数と、スクリプトの入口の慣習 |
| -er・-ers を外して辞書を引いた語(deserializer → deserialize、getters → get) | 品詞(動詞でなく名詞とする) | 動作主の名詞。全ての言語に効く |
| 語そのものが english 層以外の許可層にある | 原形にした形での禁止語・避ける同義語 | string を str、args を arg と誤って原形にしない |
| 避ける同義語の正規の語が動詞・述語接頭辞(retrieve → get、new → create) | 関数名の先頭語でない位置での避ける同義語 | 動詞の言い換えは、動詞を置く位置でだけ意味がある |
| 禁止語の `position`・`kinds` が合わない(data は末尾だけ、manager は型名の末尾だけ、do・handle は関数名の先頭だけ、str は先頭だけ、sub は末尾だけ) | 禁止語 | 雑音になる位置だけで禁止する。`subTree` の sub は接頭辞 |
| 文脈で意味が変わる禁止語(flag)を `context-words` に書いていない | 禁止語 | CLI・OS のフラグでは正しい用語 |
| `allow-compound-words = true` | `compound-word` | 利用者が連結語を許した |

### 4. 品詞と語順で緩める物

| 条件 | 外す検査 | 理由 |
| --- | --- | --- |
| 品詞を見る位置 | 関数名の先頭語と、型・値・定数の名前の末尾語だけを見る。間の語、関数名の末尾語、型名の先頭語は見ない | 英語の名前で品詞が決まるのはこの位置 |
| Rust の関数名 | 先頭語の品詞(全ての品詞を認める) | getter をフィールド名で書く(API Guidelines の C-GETTER。`in_bounds`)、コンストラクタ `empty`、コンビネータ `and_then`。代わりに語順の規則で日本語の語順を捕まえる |
| 値の名前の末尾が前置詞(`started_at`、引数の `from`・`to`) | 値の末尾語の品詞 | 慣用の名前 |
| **値・定数の名前が is・has・can・should で始まる(`is_active`、`hasChildren`、`shouldRetry`)** | **値・定数の末尾語の品詞。ただし is・has の後ろの、名詞・形容詞を兼ねない動詞の原形(`isTableExist`)は報告する** | **真偽値の名前で、末尾は状態や動作を表す。to・from・as・into・with(前置詞を兼ねる変換の接頭辞)では緩めない。分詞(-ed・-ing で終わる語、不規則な過去分詞 hidden・set など)と、can・should の後ろの動詞は英語として正しい。調べた結果は下の「述語接頭辞の例外の調査」** |
| 値・定数の名前の末尾語が、リポジトリの型名の最後の語と同じ(`notify: Notify`、`ready: Ready`) | 値・定数の末尾語の品詞 | その分野の名詞として使っている。型名はリポジトリの中の定義からだけ集める |
| テスト関数(Rust の `#[test]`・`#[tokio::test]` など) | 品詞と語順の 5 規則(語彙は検査する)。先頭語の、関数名の先頭でだけ禁止する語・言い換える語(handle・do・convert・check) | テスト名は文で書く(`returns_none_when_empty`、`handles_empty_input`)。先頭語は文の動詞。TypeScript のテストは名前を文字列で書くので、テスト関数は無い |
| 値・定数の名前で、`to` の後ろの動詞(`items_to_remove`、`valueToFind`) | 値・定数の末尾語の品詞 | 不定詞で、目的を表す |
| Java の関数名 | 先頭語の品詞(全ての品詞を認める) | 属性を返すメソッドは名詞句で書く(Effective Java の項目 68、JDK の `size()`・`hashCode()`、record が作る `name()`)。静的ファクトリは `of`・`from`。代わりに語順の規則で日本語の語順を捕まえる |
| Java の型名 | 末尾語が形容詞でもよい | インタフェースを形容詞で書く(JDK の `Comparable`・`Runnable`) |
| Java の注釈の型(`@interface`) | 型名の末尾語の品詞 | 注釈は宣言に付ける指示や条件で、動詞・前置詞で書く(JDK の `@Override`・`@SuppressWarnings`、Gson の `@Since`) |
| Java の JUnit のテスト(`@Test`・`@ParameterizedTest`・`@RepeatedTest`・`@TestFactory`・`@TestTemplate` を付けたメソッドと、JUnit 3 の `test` で始まるメソッド) | 品詞と語順の 5 規則(語彙は検査する) | テスト名は文で書く |
| TypeScript で大文字で始まる関数(React のコンポーネント、コンストラクタ関数) | 関数名の先頭語の品詞(型として末尾語を検査する) | 名前は名詞句 |
| Python の `test` で始まる関数(`test_parse`・`testParse`) | 品詞と語順の 5 規則(語彙は検査する) | pytest・unittest が集めるテスト。名前は文で書く |
| Python の route に登録する関数(`@app.route("/")`・`@router.get("/")`) | 品詞と語順の 5 規則(語彙は検査する) | 名前はエンドポイントの名前(Flask の `url_for("index")`)で、`index` とも `create` とも書く |
| Python の `@property`・`@cached_property`・setter・`@computed_field` の関数 | 関数名の先頭語の品詞(フィールドとして末尾語を検査する) | 属性として読む |
| Python の `@pytest.fixture` の関数 | 関数名の先頭語の品詞(値として末尾語を検査する) | 名前は渡す値の名前(`def app():`) |
| Python で大文字で始まる名前への代入(`JsonValue = dict[str, Any]`) | 値の末尾語の品詞(型として末尾語を検査する) | 型の別名 |
| 品詞の分からない語(`ignore-words` の語、1 文字の許可語) | 品詞 | 判定できない |
| 語順で、先頭語が動詞・述語接頭辞を兼ねる、または後ろの語が名詞を兼ねる(`start`・`cache`) | 語順 | 名詞＋動詞と決められない |
| 語順で、`to` の後ろの動詞(`worker_to_notify`) | 語順 | 不定詞 |

### 5. 利用者が抑える物

| 方法 | 働き |
| --- | --- |
| `// yogolint-disable-next-line [語]`(Python は `#`) | 次の行の報告を抑える。語を書けばその語だけ |
| `yogolint baseline`(`.yogolint/baseline.json`) | 記録した違反を報告しない |
| `yogolint check --diff <ref>` | 変更した定義だけを検査する |
| 設定 `[rules]` で重大度を `none` | その規則を報告しない |

## 述語接頭辞の例外の調査

### 調べたこと

値・定数の名前が is・has・can・should で始まるとき、末尾語の品詞を検査しない(`is_active`)。末尾語が動詞の名前も報告しなくなるので、どんな名前が報告されなくなったかを 10 のリポジトリで調べた。

- 対象は、Rust の 6 つ(ripgrep・tokio・alacritty・image・axum・rodio)と、TypeScript の 4 つ(hono・excalidraw・vuejs/core・typeorm)。
- 例外を外した版と今の版で報告を比べた。どちらも標準辞書＋ドメイン辞書を使った。
- 報告されなくなったのは **321 件**で、接頭辞ごとに is 278、should 23、has 19、can 1。
- 末尾語の語形は、辞書の品詞と語尾(-ed・-ing)で分けた。

| 接頭辞 | 末尾語 | 件数 | 例 | 英語として |
| --- | --- | --- | --- | --- |
| is | 形容詞 | 128 | `isActive`、`is_readable`、`isOpen`、`isEmpty` | 自然 |
| is | 過去分詞・現在分詞 | 87 | `is_enabled`、`isUnmounted`、`isLoading` | 自然 |
| is | 動詞の原形 | 47 | `isTableExist`(18)、`__isTeleport`、`is_redraw`、`isUnload` | **不自然** |
| is | ドメイン辞書の語・その他 | 16 | `isNullable`、`isCancelled`、`isOr` | 自然 |
| has | 過去分詞 | 10 | `hasChanged` | 自然(現在完了) |
| has | 動詞の原形 | 3 | `hasExtends`(2)、`hasAwait` | **不自然** |
| has | 形容詞・副詞・代名詞 | 6 | `has_empty`、`hasReady`、`hasAsync`、`hasElse`、`hasIt` | 一部不自然 |
| should・can | 動詞の原形 | 20 | `shouldAbort`、`should_remove`、`shouldWarn` | 自然 |
| should・can | その他 | 4 | `shouldAutoClose`、`shouldAsync`、`CAN_STRINGIFY` | ほぼ自然 |

### 見つかった問題

1. **is・has の後ろの動詞の原形を見逃す。** 50 件(is 47、has 3)あり、2 種類に分かれる。
   - **英語の誤り(37 件、全て typeorm)**: `isTableExist`・`isUniqueExist`・`isDatabaseExist`・`isSchemaExist` など。英語なら `tableExists` か `hasTable` と書く。例外を入れる前は報告していた、役に立つ検出だった。
   - **動詞を名詞として使う(13 件)**: いずれもイベント・キーワード・部品の名前を指す。
     - `is_redraw`(alacritty。RedrawRequested のイベントか)
     - `isUnload`・`isUnmount`・`isInitialLoad`(excalidraw)
     - `hasExtends`・`hasAwait`(vue。構文の extends・await があるか)
     - `__isTeleport`・`isAppear`(vue の部品と属性の名前)

     これらを報告すれば誤検出になる。
2. **has の後ろの形容詞を見逃す(3 件)。** `has_empty`(alacritty。空に一致するか)・`hasReady`・`hasAsync` は、名詞を省いた書き方。件数が少なく、意味も読み取れる。
3. **述語接頭辞の範囲が狭い。** did・was・will・does・needs などは述語接頭辞として辞書に無いので、例外に入らない。TypeScript の計測では `didTapTwice`・`wasConnected` を報告した。
4. **調べていないこと。** is などで始まる値が本当に真偽値かは、型を見ないと分からない。例外は名前の先頭語だけで決めている。

### 直したこと(2026年12月10日)

is・has の後ろに、名詞・形容詞を兼ねない動詞の原形が来たときだけ、末尾語の品詞を報告するようにした。can・should の後ろの動詞の原形は英語として正しいので、今のまま報告しない。

- 分詞は報告しない。-ed・-ing で終わる語(`isEnabled`・`is_write_vectored`・`isOwning`)と、不規則な過去分詞(`isHidden`、原形と同じ形の `isSet`・`isRead`)。
- 汎用動詞辞書の open・close・clear に形容詞の品詞を足した(`isOpen` を報告しないため)。
- 10 のリポジトリで測り直すと、正しい検出が 37 件、誤検出が 13 件増えた。誤検出は、vuejs/core の 10 件で確かめたとおり、teleport・await などを名詞としてドメイン辞書に入れれば消える。
- open・close・clear が動詞だけでなくなったので、語順の規則の報告が 11 件消えた。正しい検出を失ったのは `polygonClose` の 1 件で、残りは誤検出か外部の名前(`endOpenTag`・`env_clear`)。
