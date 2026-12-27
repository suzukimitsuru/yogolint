# 変更履歴

版の付け方は [Semantic Versioning](https://semver.org/lang/ja/) に従う。1.0.0 から何を変えないかは、[README.md の「版と互換」](README.md#版と互換)にある。0.x の間は、設定・辞書の書き方や規則名が版ごとに変わりうる。

## 0.9.1(2026年12月27日)

0.9.0 を実際のリポジトリで使って見つかった問題を直した。

- **ドメイン辞書の書き間違いで止まるようにした(終了コード 2)。** 無い品詞(`pos = "nuon"`)、空の語、空白や英数字以外を含む語、同じ語の重複を、全て挙げて知らせる。前は黙って読み込み、検査に効かなかった。止まったら、示された項目を直す
- 構文エラーで定義を読めなかった行を、`syntax-error`(info)で知らせるようにした。前は、マージの衝突の印が残ったファイルなどを、何も知らせずに 0 件としていた
- `.gitignore` が無くても、`node_modules` とビルドの生成物(`Cargo.toml` の隣の `target` など)を検査しないようにした。直に指定すれば検査する。ベースラインにこれらの記録があれば、`yogolint baseline --prune` で除ける
- 消したファイルや名前を変えたファイルの記録がベースラインに残っていれば、`check` が知らせるようにした。前は、`yogolint baseline --prune` を実行するまで分からなかった
- 標準辞書に vs と pre を足した(`arrayVsNull`・`pre_release`)

## 0.9.0(2026年12月26日)

VSCode 拡張だけで、検査・ドメイン辞書・ベースライン・設定を扱えるようにした。0.8.0 の設定・辞書・ベースラインは、そのまま使える。

- 1文字の名前を、使う範囲が狭ければ報告しないようにした。クロージャの引数とローカル変数は、宣言した行から最後に使う行までが3行以内なら `short-word` で報告しない。行数は設定 `short-name-max-lines` で変えられ、`0` なら前と同じく全て報告する。関数の引数・フィールドなど外から見える名前と、複数の語の中の1文字(`value_a`)は、今までどおり報告する
- `yogolint baseline --prune` を足した。もう報告されない記録だけをベースラインから除き、新しい報告は加えない
- VSCode 拡張で、未知語をクイックフィックスでドメイン辞書に加えられるようにした。品詞(名詞・動詞・形容詞)を選ぶと、`.yogolint/dicts/domain.toml` の末尾に項目を足して保存し、説明を書く所へカーソルを移す。辞書が無ければ作る
- VSCode 拡張に、コマンド「yogolint: ワークスペースを検査」を足した。開いていないファイルも検査して「問題」パネルに出す
- VSCode 拡張に、コマンド「yogolint: 未知語を一覧して辞書に加える」を足した。ワークスペースの未知語を出現回数の多い順に並べ、選んだ語をドメイン辞書に加える
- VSCode 拡張に、コマンド「yogolint: ベースラインを記録する」を足した。加える件数と除く件数を示し、確かめてから `.yogolint/baseline.json` に書く。直した分だけを除くこともできる
- VSCode 拡張に、コマンド「yogolint: 設定とドメイン辞書を作る」と「yogolint: 標準辞書を書き出す(参照用)」を足した。前者は `yogolint.toml` と `.yogolint/dicts/domain.toml` のひな形を作って開く。後者は CLI の `yogolint dicts export` と同じファイルを書き出す
- README.md と拡張の README を、VSCode 拡張だけで始める手順を先にして書き直した。数字を含む語をドメイン辞書に登録する方法も書いた
- ベースラインの記録が多いときの `check` と `baseline` を速くした(記録 9,032 件のリポジトリで、`check` が 5.1 秒から 2.9 秒)
- VSCode 拡張(言語サーバー)が、ワークスペースに後から加えたフォルダも検査するようにした。前は、拡張を起動し直すまで検査しなかった

## 0.8.0(2026年12月26日)

設定・辞書・ベースラインの互換を壊す変更がある。**CLI と VSCode 拡張は、同時に 0.8.0 に上げる。** 0.7.0 は新しい置き場所を知らないので、エラーを出さずに、ドメイン辞書とベースライン無しで検査してしまう。

前の版からの移し方(古い書き方が残っていれば、直し方を示して終了コード 2 で止まる):

| 0.7.0 まで | 0.8.0 から |
| --- | --- |
| 設定の `dictionaries` に書いたドメイン辞書 | `.yogolint/dicts/domain.toml` に移し、`dictionaries` の行を消す。ファイルが分かれていれば1つにまとめる |
| 設定の `dictionaries` に書いた標準辞書の層(deny など) | 変えた項目だけを `.yogolint/dicts/domain.toml` に写す |
| `.yogolint-baseline.json`、設定の `baseline` | `.yogolint/baseline.json` に移し、`baseline` の行を消す |
| 設定の `ignore-paths` | 同じ働きの `exclude` に書く |
| 辞書の `[[terms]]` の `ja`・`definition` | `description` の1つにまとめる |
| 辞書の `[[deny]]` の `pos` | 消す(使っていなかった) |

- ドメイン辞書とベースラインの置き場所を固定した。設定の `dictionaries`・`baseline` をやめた
- `yogolint.toml` か `.yogolint/` を、親のディレクトリをたどって探すようにした。下位のディレクトリで実行しても、リポジトリの設定と辞書を使う。前は、設定が無いものとして既定値で検査していた。言語サーバーも同じ
- 標準辞書を層ごと差し替える機能をやめた。検査には、いつも埋め込みの標準辞書を使う
- `yogolint dicts export` は、標準辞書を参照用の読み取り専用のファイルとして `.yogolint/dicts/general/` に書き出すようにした。yogolint はこのファイルを読み込まない。ファイル名は層の名前にした(`general-verbs.toml` → `verbs.toml`、`general-nouns.toml` → `nouns.toml`)。引数 `--out`・`--force` をやめた
- ドメイン辞書に標準辞書と同じ禁止語(`[[deny]]`)を書けば、ドメイン辞書の項目を使うようにした。前は標準辞書の項目が使われていた
- 辞書のファイルが空なら、空であることを示すようにした
- ドメイン辞書に登録した語を、標準辞書の避ける同義語として報告しないようにした。前は、`check` を登録しても「check → validate を使う」と報告していた。禁止語と、ドメイン辞書に自分で書いた `avoid` は、今までどおり報告する
- 標準辞書を直した。general を禁止語 common の異表記から外し(`general_path` のような「一般の」の意味で使う)、tech 層に crlf、nouns 層に diagnostic を足した
- 標準辞書に、製品名・規格名と版が一続きの語(junit3・ipv6・http2・html5・iso8601・JWT の署名方式 hs256 など)と、他の言語の固定長の数値型(int64・uint8・float32 など)を足した。これらを含む名前(`junit3`・`isIPv4`)を連番として報告しない。`html2`・`json2` のような連番は今までどおり報告する
- 辞書に `[numbers]` の表を加え、後ろの数字が版(`version`)・課題番号(`issue`)になる語を書けるようにした。語とすぐ後ろの数字の組(`JAVA_9`・`ResponseV2`・`testLang100`)は、連番・短い語として報告せず、名詞として判定する。標準辞書には版の語(java・py・python・since・v)を載せた。`v` は前に別の語があるときだけ版とみなす(`v2` だけの名前は連番)。課題の接頭辞はプロジェクトのドメイン辞書に書く

## 0.7.0(2026年12月12日)

- Java に対応した(`.java`)。設定 `languages` の名前は `java` で、既定の `languages` に加えた。属性を返すメソッドは名詞で書く(`size()`・`name()`)ので、関数名の先頭語の品詞は検査しない。型名は形容詞で終わってもよい(`Comparable`)。注釈の型(`@interface`)は品詞を検査しない。JUnit のテスト(`@Test` など)は品詞の位置を検査しない。コンストラクタ・`@Override`・無名クラスのメソッド・`static void main`・使わない値の `ignored`・`unused` は、名前が外部で決まるので検査しない
- VSCode 拡張が Java の文書も検査する
- テスト関数の先頭語の、関数名の先頭でだけ禁止・言い換える語(handle・do・check)を報告しないようにした。値の名前の `to` の後ろの動詞(`items_to_remove`)は品詞を検査しないようにした。全ての言語に効く
- 標準辞書に Java の技術用語(charset・jdk・codepoint・appendable など)を足した

## 0.6.0(2026年12月11日)

- Python に対応した(`.py`)。設定 `languages` の名前は `python` で、既定の `languages` に加えた。`@property` などはフィールド、`@pytest.fixture` の関数は値、大文字で始まる名前への代入は型の別名として検査する。`test` で始まる関数と route に登録する関数(`@app.route`)は品詞の位置を検査しない。前後に `__` を付けた名前・`self`・`@override`・`@overload`・pytest のフックなどは、名前が外部で決まるので検査しない。同じ有効範囲で代入し直した名前は1度だけ検査する
- VSCode 拡張が Python の文書も検査する
- -er・-ers を外して辞書を引いた語(deserializer・getters)を、動詞でなく名詞として扱うようにした。全ての言語に効く
- 標準辞書に Python の技術用語(dict・kwargs・dataclass など)と callable・mock を足し、time・list・stream・tag に動詞の品詞を足した

## 0.5.0(2026年12月10日)

- TypeScript に対応した(`.ts`・`.mts`・`.cts` と `.tsx`)。設定 `languages` の名前は `typescript` で、既定の `languages` に加えた。大文字で始まる関数(コンポーネント)は型として、getter・setter はフィールドとして検査する。コンストラクタ・`override`・オブジェクトリテラルのメソッド・`declare` の中・多重定義のシグネチャは、名前が外部で決まるので検査しない
- VSCode 拡張が TypeScript と TypeScript React の文書も検査する
- 標準辞書に Web・TypeScript の技術用語(dom・svg・jsx など)と、テストで名詞として使う actual・expected を足した
- `is`・`has`・`can`・`should` で始まる値・定数(`is_active`・`isOpen`)は真偽値の名前とみなし、末尾語の品詞を検査しないようにした。ただし `is`・`has` の後ろの動詞の原形(`isTableExist`)は報告する。分詞(`isEnabled`・`isHidden`)と、`can`・`should` の後ろの動詞(`shouldRetry`)は報告しない
- 汎用動詞辞書の open・close・clear に形容詞の品詞を足した(`isOpen`)。名詞の後ろの open・close・clear(`fileOpen`)は、語順の規則で報告しなくなった
- 略語 `sub` は名前の最後の語(`sub`・`prev_sub`)のときだけ報告するようにした。`sub_tree`・`subQuery` の接頭辞は報告しない。規則は avoided-word(→ subtraction)から denied-word に変わった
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
