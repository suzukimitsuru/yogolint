# yogolint for VS Code

[yogolint](https://github.com/suzukimitsuru/yogolint) は、定義名(関数・型・値・定数の名前)を構成する単語を用語辞書と照合し、禁止語・避ける同義語・未知語・品詞の誤りを報告する lint です。この拡張は、開いている文書を保存前の内容で検査し、「問題」パネルと波線に出します。コマンドで、ワークスペースの全てのファイルも検査できます。

対応する言語は、Rust、TypeScript(`.ts`・`.mts`・`.cts`・`.tsx`)、Python(`.py`)、Java(`.java`)です。

## 動作の例

`src/order.ts`:

```ts
class OrderMgr {}
function retrieveOrder() {}
function printShukkaDate() {}
```

このファイルを開くと、名前に波線が付き、「問題」パネルに報告が出ます。

![src/order.ts の報告を出した「問題」パネル](https://github.com/suzukimitsuru/yogolint/raw/HEAD/editors/vscode/images/problems.png)

書式(PascalCase・camelCase)はどれも正しいのに、`OrderMgr` の mgr は禁止語、`retrieveOrder` の retrieve は避ける同義語、`printShukkaDate` の shukka は辞書にない語として報告されます。報告のコード(`denied-word` など)から、[規則の一覧](https://github.com/suzukimitsuru/yogolint#規則)を開けます。

## 始め方

必要な物は、この拡張だけです。検査をする実行ファイルは拡張に入っていて、設定も辞書も無しで始められます。

1. **ファイルを開く**: 対応する言語のファイルを開くと、名前に波線が付き、「問題」パネルに報告が出ます
2. **全体を見る**: コマンドパレット(`Ctrl+Shift+P`・macOS では `Cmd+Shift+P`)で「yogolint: ワークスペースを検査」を実行すると、開いていないファイルの報告も出ます
3. **業務の用語を辞書に加える**: 「yogolint: 未知語を一覧して辞書に加える」で、よく使う語から順に加えます。加えた語は報告されなくなります
4. **残りを記録する**: 既にあるコードの報告が多ければ、「yogolint: ベースラインを記録する」で今ある報告を記録し、新しい報告だけを直していきます
5. **共有する**: できた `.yogolint/` フォルダ(作っていれば `yogolint.toml` も)をコミットすると、ほかの人や CI でも同じ辞書と記録で検査できます

それぞれの詳しい使い方は、下の節にあります。

## 未知語をドメイン辞書に加える

`shukka` のような業務の用語は、ドメイン辞書に登録すれば報告されなくなります。

1. 未知語の波線にカーソルを置き、クイックフィックス(電球のアイコン、または `Ctrl+.`・macOS では `Cmd+.`)を開きます
2. 「shukka を名詞としてドメイン辞書に加える」を選びます。動詞・形容詞も選べます
3. `.yogolint/dicts/domain.toml` の末尾に項目が加わり、保存されます。カーソルが `description` に移るので、訳語や説明を書いて保存します

辞書が無ければ作ります。既に書いてあるコメントや項目の並びは変えません。辞書に保存していない変更があれば、一緒に保存されます。

```toml
# .yogolint/dicts/domain.toml
version = 1
layer = "domain"

[[terms]]
word = "shukka"
pos = "noun"
description = "出荷"
```

### 未知語を一覧する

コマンドパレットで「yogolint: 未知語を一覧して辞書に加える」を実行すると、ワークスペースの未知語が出現回数の多い順に並びます。開いていないファイルの語も数えます。辞書を育て始めるときに使います。

- 語を選び、品詞を選ぶと、上と同じようにドメイン辞書に加わります
- 語の右のアイコンで、その語を使っている例を開きます。略語や誤字なら、辞書に加えずに名前を直してください
- ベースラインに記録した報告の語も並びます

### 手で書く項目

次の項目は、`.yogolint/dicts/domain.toml` を開いて書きます。書き方は、yogolint の README の「[ドメイン辞書の作り方](https://github.com/suzukimitsuru/yogolint#ドメイン辞書の作り方)」にあります。

- 展開すべき略語(`shpmt` → shipment)
- 数字を含む語(`jis8`)と、後ろに版や課題番号が付く語

## ワークスペースの全てのファイルを検査する

コマンドパレットで「yogolint: ワークスペースを検査」を実行すると、開いていないファイルの報告も「問題」パネルに出ます。終わると、ファイルの数と報告の件数を知らせます。

- 一度実行すると、設定・辞書・ベースラインを変えるたびに、全てのファイルを検査し直します。辞書に語を加えれば、開いていないファイルの報告も消えます
- 開いていないファイルを VS Code の外で変えたときは(ブランチの切り替えなど)、もう一度実行してください
- 開いている文書だけの検査に戻すには、コマンド「開発者: ウィンドウの再読み込み」を実行します

## 既存のコードに導入する

既にあるコードの報告が多いときは、今ある報告をベースライン(`.yogolint/baseline.json`)に記録し、新しい報告だけを直していけます。コマンドパレットで「yogolint: ベースラインを記録する」を実行します。

- 初めて記録するときは、件数を確かめてから、今ある報告を全て記録します。記録した報告は「問題」パネルで情報になり、文に「(ベースラインに記録済み)」が付きます。CLI の `yogolint check` は報告しません
- 記録した名前を直したら、もう一度実行して「直した分だけ除く」を選びます。新しい報告は加えません
- 「今の報告を全て記録し直す」を選ぶと、新しい報告も記録されて警告されなくなります。加える件数を確かめてから選んでください
- 保存してあるファイルから数えます。先に保存してください

`.yogolint/baseline.json` は、コミットして CI やほかの人と共有します。ベースラインの働きは、yogolint の README の「[既存のコードに導入する](https://github.com/suzukimitsuru/yogolint#既存のコードに導入するベースライン)」に、例を挙げて説明しています。

## yogolint.toml の設定

ワークスペースのフォルダに `yogolint.toml` を置くと、検査の設定を変えられます。コマンドパレットの「yogolint: 設定とドメイン辞書を作る」で、`yogolint.toml` と `.yogolint/dicts/domain.toml` のひな形を作れます。項目は全てコメントなので、使う物だけ行頭の `# ` を消して書き換えます。既にあるファイルは変えません。

フォルダに `yogolint.toml` も `.yogolint/` も無ければ、親のフォルダをたどって探します。どこにも無ければ既定の設定で、対応する全ての言語のファイルを検査します。

```toml
# yogolint.toml
languages = ["typescript"]            # 検査する言語。既定は対応する全ての言語
include = ["src/**"]                  # 検査するファイル。yogolint.toml のあるフォルダからの相対パス
exclude = ["**/generated/**"]         # 検査しないファイル

[rules]
unknown-word = "error"                # 規則ごとの重大度(error / warning / info / none)
```

`languages`・`include`・`exclude` から外れるファイルと、`node_modules` やビルドの生成物のフォルダにあるファイルは、開いても検査しません。設定や辞書を保存すれば、開いている文書を検査し直します。全ての項目は、[yogolint の README の「設定 yogolint.toml」](https://github.com/suzukimitsuru/yogolint#設定-yogolinttoml)にあります。

## 標準辞書を見る

検査に使う標準辞書は、拡張の実行ファイルに入っています。中身を確かめるには、コマンドパレットで「yogolint: 標準辞書を書き出す(参照用)」を実行します。`.yogolint/dicts/general/` に、読み取り専用のファイルを6つ書き出します。

書き出したファイルを編集しても、検査は変わりません。標準辞書の判定を変えるには、ドメイン辞書に書きます。書き方は、[yogolint の README の「標準辞書を見る・変える」](https://github.com/suzukimitsuru/yogolint#標準辞書を見る変えるyogolint-dicts-export)にあります。書き出したファイルはいつでも作り直せるので、`.gitignore` に `.yogolint/dicts/general/` を書いておけば、コミットせずに済みます。

## CI やコマンドラインでも使う

同じ検査を、`yogolint` コマンドでも実行できます。設定(`yogolint.toml`)・ドメイン辞書・ベースラインは、拡張と同じファイルを使います。コマンドは、拡張と同じ版にそろえてください。入れ方は、yogolint の README の「[コマンドラインで使う](https://github.com/suzukimitsuru/yogolint#コマンドラインで使う)」にあります。

## VSCode の設定

| 設定 | 既定値 | 働き |
| --- | --- | --- |
| `yogolint.enable` | `true` | 検査するか |
| `yogolint.path` | `""` | yogolint の実行ファイルのパス。空なら拡張に同梱のものを使い、同梱が無ければ PATH の `yogolint` を使う |

`yogolint.toml` の設定は CLI と共有します。上の2つは、VSCode だけの設定です。
