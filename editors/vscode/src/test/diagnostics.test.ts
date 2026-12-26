import * as assert from "assert";
import * as vscode from "vscode";

const WAIT_MS = 30_000;

function reported(uri: vscode.Uri): vscode.Diagnostic[] {
  return vscode.languages.getDiagnostics(uri).filter((diagnostic) => diagnostic.source === "yogolint");
}

function code(diagnostic: vscode.Diagnostic): string {
  const value = diagnostic.code;
  return String(typeof value === "object" ? value.value : value);
}

/** 報告が条件に合うまで待つ */
async function waitFor(uri: vscode.Uri, matches: (diagnostics: vscode.Diagnostic[]) => boolean): Promise<vscode.Diagnostic[]> {
  const deadline = Date.now() + WAIT_MS;
  for (;;) {
    const diagnostics = reported(uri);
    if (matches(diagnostics)) {
      return diagnostics;
    }
    if (Date.now() > deadline) {
      throw new Error(`報告が条件に合わない: ${JSON.stringify(diagnostics.map((diagnostic) => diagnostic.message))}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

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
});
