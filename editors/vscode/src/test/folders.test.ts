import * as assert from "assert";
import * as path from "path";
import * as vscode from "vscode";
import { code, waitFor } from "./reports";

suite("yogolint: ワークスペースのフォルダ", () => {
  test("後から加えたフォルダを、その辞書で検査し、外すと報告を消す", async () => {
    const first = vscode.workspace.workspaceFolders![0].uri;
    const second = vscode.Uri.file(path.join(path.dirname(first.fsPath), "second"));
    const source = (folder: vscode.Uri) => vscode.Uri.joinPath(folder, "src", "lib.rs");
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(source(first)));
    // 初めからあるフォルダには辞書が無い
    const diagnostics = await waitFor(source(first), (found) => found.length > 0);
    assert.deepStrictEqual(diagnostics.map(code), ["denied-word", "unknown-word"]);

    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(source(second)));
    assert.ok(vscode.workspace.updateWorkspaceFolders(1, 0, { uri: second }));
    // 加えたフォルダのドメイン辞書に shukka がある
    const added = await waitFor(source(second), (found) => found.length > 0);
    assert.deepStrictEqual(added.map(code), ["denied-word"]);

    assert.ok(vscode.workspace.updateWorkspaceFolders(1, 1));
    await waitFor(source(second), (found) => found.length === 0);
  });
});
