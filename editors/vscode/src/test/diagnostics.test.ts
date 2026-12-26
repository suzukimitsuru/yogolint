import * as assert from "assert";
import * as vscode from "vscode";
import { code, waitFor } from "./reports";

async function edit(change: (edit: vscode.WorkspaceEdit) => void): Promise<void> {
  const workspaceEdit = new vscode.WorkspaceEdit();
  change(workspaceEdit);
  assert.ok(await vscode.workspace.applyEdit(workspaceEdit));
}

suite("yogolint", () => {
  const folder = () => vscode.workspace.workspaceFolders![0].uri;
  const source = () => vscode.Uri.joinPath(folder(), "src", "lib.rs");
  const addOrderMgr = () => edit((change) => change.insert(source(), new vscode.Position(1, 0), "/* 😀 */ struct OrderMgr;\n"));
  const removeOrderMgr = () => edit((change) => change.delete(source(), new vscode.Range(1, 0, 2, 0)));

  test("開いた文書を保存前の内容で検査し、変更で検査し直す", async () => {
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(source()));
    await addOrderMgr();
    const diagnostics = await waitFor(source(), (found) => found.length > 0);
    assert.deepStrictEqual(diagnostics.map(code), ["denied-word"]);
    const { start, end } = diagnostics[0].range;
    // 😀 は UTF-16 で 2 単位
    assert.deepStrictEqual([start.line, start.character, end.line, end.character], [1, 21, 1, 24]);
    assert.strictEqual(diagnostics[0].severity, vscode.DiagnosticSeverity.Warning);

    await removeOrderMgr();
    await waitFor(source(), (found) => found.length === 0);
  });

  test("TypeScript(TSX)の文書も検査する", async () => {
    const view = vscode.Uri.joinPath(folder(), "src", "view.tsx");
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(view));
    const diagnostics = await waitFor(view, (found) => found.length > 0);
    // 大文字で始まる関数(コンポーネント)は報告しない。値の mgr は未知語
    assert.deepStrictEqual(diagnostics.map(code), ["unknown-word"]);
    const { start, end } = diagnostics[0].range;
    assert.deepStrictEqual([start.line, start.character, end.line, end.character], [1, 13, 1, 16]);
  });

  test("Python の文書も検査する", async () => {
    const order = vscode.Uri.joinPath(folder(), "src", "order.py");
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(order));
    const diagnostics = await waitFor(order, (found) => found.length > 0);
    // route に登録する関数は品詞の位置を検査しない。値の mgr は未知語
    assert.deepStrictEqual(diagnostics.map(code), ["unknown-word"]);
    const { start, end } = diagnostics[0].range;
    assert.deepStrictEqual([start.line, start.character, end.line, end.character], [2, 10, 2, 13]);
  });

  test("Java の文書も検査する", async () => {
    const order = vscode.Uri.joinPath(folder(), "src", "Order.java");
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(order));
    const diagnostics = await waitFor(order, (found) => found.length > 0);
    // 属性を返すメソッドは名詞で書ける。値の mgr は未知語
    assert.deepStrictEqual(diagnostics.map(code), ["unknown-word"]);
    const { start, end } = diagnostics[0].range;
    assert.deepStrictEqual([start.line, start.character, end.line, end.character], [2, 11, 2, 14]);
  });

  test("ドメイン辞書を作り、消すと、検査し直す", async () => {
    const view = vscode.Uri.joinPath(folder(), "src", "view.tsx");
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(view));
    await waitFor(view, (found) => found.length === 1);
    const dictionary = vscode.Uri.joinPath(folder(), ".yogolint", "dicts", "domain.toml");
    const text = 'version = 1\nlayer = "domain"\n\n[[terms]]\nword = "mgr"\npos = "noun"\ndescription = "試験"\n';
    await vscode.workspace.fs.writeFile(dictionary, new TextEncoder().encode(text));
    // 標準辞書の禁止語 manager の異表記 mgr は型名だけの禁止なので、値の mgr は登録すれば報告しない
    await waitFor(view, (found) => found.length === 0);
    await vscode.workspace.fs.delete(dictionary);
    await waitFor(view, (found) => found.length === 1);
  });

  test("未知語をクイックフィックスでドメイン辞書に加える", async () => {
    const view = vscode.Uri.joinPath(folder(), "src", "view.tsx");
    const dictionary = vscode.Uri.joinPath(folder(), ".yogolint", "dicts", "domain.toml");
    const addWord = async (word: string, pos: string) => {
      const [diagnostic] = await waitFor(view, (found) => found.some((item) => item.message.startsWith(`${word}:`)));
      const actions = await vscode.commands.executeCommand<vscode.CodeAction[]>("vscode.executeCodeActionProvider", view, diagnostic.range);
      const action = actions.find((item) => item.title === `${word} を${pos}としてドメイン辞書に加える`);
      assert.ok(action?.command, JSON.stringify(actions.map((item) => item.title)));
      await vscode.commands.executeCommand(action.command.command, ...(action.command.arguments ?? []));
    };
    const readDictionary = async () => new TextDecoder().decode(await vscode.workspace.fs.readFile(dictionary)).replace(/\r\n/g, "\n");
    const cursorLine = () => {
      const editor = vscode.window.activeTextEditor!;
      return [editor.document.lineAt(editor.selection.active).text, editor.selection.active.character];
    };

    // 辞書が無ければ作る
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(view));
    await addWord("mgr", "名詞");
    const first = 'version = 1\nlayer = "domain"\n\n[[terms]]\nword = "mgr"\npos = "noun"\ndescription = ""\n';
    assert.strictEqual(await readDictionary(), first);
    // カーソルは、説明を書く引用符の間にある
    assert.deepStrictEqual(cursorLine(), ['description = ""', 'description = "'.length]);
    await waitFor(view, (found) => found.length === 0);

    // 保存していない変更と、利用者が書いたコメント・並びを残して、末尾に加える
    const comment = "# 出荷の用語\n[numbers]\nissue = []";
    await edit((change) => change.insert(dictionary, new vscode.Position(first.split("\n").length, 0), comment));
    await edit((change) => change.insert(view, new vscode.Position(0, 0), "const shukka = 1;\n"));
    await addWord("shukka", "動詞");
    assert.strictEqual(await readDictionary(), `${first}${comment}\n\n[[terms]]\nword = "shukka"\npos = "verb"\ndescription = ""\n`);
    assert.deepStrictEqual(cursorLine(), ['description = ""', 'description = "'.length]);
    await waitFor(view, (found) => found.every((item) => code(item) !== "unknown-word"));

    await edit((change) => change.delete(view, new vscode.Range(0, 0, 1, 0)));
    await vscode.workspace.fs.delete(dictionary);
    await waitFor(view, (found) => found.length === 1);
  });

  test("未知語の一覧から、ドメイン辞書に加える", async () => {
    const dictionary = vscode.Uri.joinPath(folder(), ".yogolint", "dicts", "domain.toml");
    const view = vscode.Uri.joinPath(folder(), "src", "view.tsx");
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(view));
    await waitFor(view, (found) => found.length === 1);
    let finished = false;
    const listing = vscode.commands.executeCommand("yogolint.listUnknownWords").then(() => (finished = true));
    // 一覧の先頭の語(最も多い mgr)を選び、品詞の先頭(名詞)を選ぶ。一覧が出る前の操作は何もしない
    const deadline = Date.now() + 30_000;
    while (!finished && Date.now() < deadline) {
      await vscode.commands.executeCommand("workbench.action.acceptSelectedQuickOpenItem");
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
    assert.ok(finished, "一覧が終わらない");
    await listing;
    const text = new TextDecoder().decode(await vscode.workspace.fs.readFile(dictionary)).replace(/\r\n/g, "\n");
    assert.strictEqual(text, 'version = 1\nlayer = "domain"\n\n[[terms]]\nword = "mgr"\npos = "noun"\ndescription = ""\n');
    await waitFor(view, (found) => found.length === 0);
    await vscode.workspace.fs.delete(dictionary);
    await waitFor(view, (found) => found.length === 1);
  });

  test("件数を確かめてから、ベースラインを記録する", async () => {
    const baseline = vscode.Uri.joinPath(folder(), ".yogolint", "baseline.json");
    const item = vscode.Uri.joinPath(folder(), "src", "item.ts");
    const write = (text: string) => vscode.workspace.fs.writeFile(item, new TextEncoder().encode(text));
    const recorded = async () => {
      const text = new TextDecoder().decode(await vscode.workspace.fs.readFile(baseline));
      return (JSON.parse(text).findings as { identifier: string; path: string }[])
        .filter((entry) => entry.path === "src/item.ts")
        .map((entry) => entry.identifier);
    };
    // 確認のダイアログはテストの中では開けないので、答えを決めて差し替える
    const window = vscode.window as unknown as Record<string, unknown>;
    const { showWarningMessage, showQuickPick } = vscode.window;
    const record = () => vscode.commands.executeCommand<string | undefined>("yogolint.recordBaseline");
    try {
      await write("class OrderMgr {}\nclass UserMgr {}\n");
      // やめれば書かない
      window.showWarningMessage = async () => undefined;
      assert.strictEqual(await record(), undefined);
      await assert.rejects(async () => vscode.workspace.fs.stat(baseline));

      let question = "";
      window.showWarningMessage = async (message: string, _options: unknown, accept: string) => {
        question = message;
        return accept;
      };
      assert.match((await record()) ?? "", /件の報告を記録した/);
      assert.match(question, /^記録に無い報告 \d+ 件を、ベースラインに加えますか\?$/);
      assert.deepStrictEqual(await recorded(), ["OrderMgr", "UserMgr"]);

      // 直した分だけ除く方が先にあり、新しい報告は加えない
      await write("class OrderMgr {}\nclass StockMgr {}\n");
      window.showQuickPick = async (choices: { label: string }[]) => {
        assert.deepStrictEqual(
          choices.map((choice) => choice.label),
          ["直した分だけ除く(1 件)", "今の報告を全て記録し直す(1 件を加え、1 件を除く)"],
        );
        return choices[0];
      };
      assert.match((await record()) ?? "", /もう報告されない 1 件を除いた/);
      assert.deepStrictEqual(await recorded(), ["OrderMgr"]);
    } finally {
      Object.assign(window, { showWarningMessage, showQuickPick });
      await vscode.workspace.fs.delete(item);
      await vscode.workspace.fs.delete(baseline);
    }
    // ベースラインが無くなれば、記録した報告は警告に戻る
    const view = vscode.Uri.joinPath(folder(), "src", "view.tsx");
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(view));
    await waitFor(view, (found) => found.length === 1 && found[0].severity === vscode.DiagnosticSeverity.Warning);
  });

  test("設定とドメイン辞書を作り、標準辞書を書き出す", async () => {
    const config = vscode.Uri.joinPath(folder(), "yogolint.toml");
    const dictionary = vscode.Uri.joinPath(folder(), ".yogolint", "dicts", "domain.toml");
    const general = vscode.Uri.joinPath(folder(), ".yogolint", "dicts", "general");
    const create = () => vscode.commands.executeCommand<string>("yogolint.createFiles");
    try {
      assert.strictEqual(await create(), "yogolint.toml と .yogolint/dicts/domain.toml を作った");
      assert.strictEqual(vscode.window.activeTextEditor?.document.uri.toString(), config.toString());
      assert.strictEqual(await create(), "設定とドメイン辞書は既にある");
      const text = new TextDecoder().decode(await vscode.workspace.fs.readFile(dictionary));
      assert.ok(text.startsWith('version = 1\nlayer = "domain"\n'), text);

      const message = await vscode.commands.executeCommand<string>("yogolint.exportDictionaries");
      assert.match(message, /^標準辞書 6 個を \.yogolint\/dicts\/general に書き出した/);
      assert.strictEqual((await vscode.workspace.fs.readDirectory(general)).length, 6);
    } finally {
      await vscode.commands.executeCommand("workbench.action.closeAllEditors");
      for (const uri of [config, dictionary]) {
        await vscode.workspace.fs.delete(uri);
      }
    }
  });

  test("無効にすると報告を消し、有効に戻すと検査し直す", async () => {
    await addOrderMgr();
    await waitFor(source(), (found) => found.length > 0);
    const settings = vscode.workspace.getConfiguration("yogolint");
    await settings.update("enable", false, vscode.ConfigurationTarget.Workspace);
    await waitFor(source(), (found) => found.length === 0);
    await settings.update("enable", true, vscode.ConfigurationTarget.Workspace);
    await waitFor(source(), (found) => found.length > 0);
    await removeOrderMgr();
  });

  // 一度実行すると、開いていないファイルも検査し続けるので、最後に置く
  test("ワークスペースの全てのファイルを検査する", async () => {
    // 開いたことのないファイル。`[id].ts` は URI で書き換えの要る名前
    const item = vscode.Uri.joinPath(folder(), "src", "[id].ts");
    await vscode.workspace.fs.writeFile(item, new TextEncoder().encode("function load(shukka: number) {}\n"));
    const message = await vscode.commands.executeCommand<string>("yogolint.checkWorkspace");
    assert.match(message, /^5 ファイル: エラー 0 件、警告 \d+ 件、情報 \d+ 件$/);
    const diagnostics = await waitFor(item, (found) => found.length > 0);
    assert.deepStrictEqual(diagnostics.map(code), ["unknown-word"]);
    assert.ok(vscode.workspace.textDocuments.every((document) => document.uri.toString() !== item.toString()));

    await vscode.workspace.fs.delete(item);
    await vscode.commands.executeCommand("yogolint.checkWorkspace");
    await waitFor(item, (found) => found.length === 0);
  });
});
