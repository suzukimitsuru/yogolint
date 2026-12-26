// ドメイン辞書(.yogolint/dicts/domain.toml)への書き込み。

import * as vscode from "vscode";

/** 加える項目。言語サーバーが、クイックフィックスと未知語の一覧に付ける */
export interface NewTerm {
  /** ドメイン辞書の URI */
  dictionary: string;
  /** 辞書が無いか空なら、初めに書く文 */
  header: string;
  /** 加える項目。`description = ""` の行を含む */
  entry: string;
}

export function isDomainDictionary(uri: vscode.Uri): boolean {
  return uri.path.endsWith("/.yogolint/dicts/domain.toml");
}

/** 項目を辞書の末尾に加えて保存し、説明(description)を書く所へカーソルを移す。辞書が無ければ作る */
export async function addTerm(term: NewTerm): Promise<void> {
  const uri = vscode.Uri.parse(term.dictionary);
  try {
    const isNew = !(await exists(uri));
    if (isNew) {
      // 親のフォルダも作られる。空の辞書は誤りになるので、初めから見出しを書いておく
      await vscode.workspace.fs.writeFile(uri, new TextEncoder().encode(term.header));
    }
    // 辞書を編集中なら、保存前の内容の末尾に加える
    const document = await vscode.workspace.openTextDocument(uri);
    if (isNew) {
      await waitForText(document, term.header);
    }
    const editor = await vscode.window.showTextDocument(document);
    const text = document.getText();
    const end = document.positionAt(text.length);
    const inserted = separator(text, term.header) + term.entry;
    const edit = new vscode.WorkspaceEdit();
    edit.insert(uri, end, inserted);
    if (!(await vscode.workspace.applyEdit(edit))) {
      throw new Error("編集できない");
    }
    const marker = 'description = "';
    const lines = inserted.slice(0, inserted.lastIndexOf(marker) + marker.length).split("\n");
    const last = lines[lines.length - 1].length;
    const cursor = new vscode.Position(end.line + lines.length - 1, lines.length === 1 ? end.character + last : last);
    editor.selection = new vscode.Selection(cursor, cursor);
    editor.revealRange(new vscode.Range(cursor, cursor));
    if (!(await document.save())) {
      throw new Error("保存できない");
    }
  } catch (error) {
    void vscode.window.showErrorMessage(`ドメイン辞書 ${uri.fsPath} に加えられない: ${error instanceof Error ? error.message : error}`);
  }
}

/**
 * 文書が、書いたばかりのファイルの内容になるまで待つ。消えた辞書をタブで開いたままだと、VS Code は古い内容を
 * 持っていて、後から読み直す。その途中で編集すると拒まれる
 */
async function waitForText(document: vscode.TextDocument, text: string): Promise<void> {
  for (let count = 0; count < 50 && !document.isDirty && document.getText() !== text; count++) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

/** 今の内容と新しい項目の間に、空行が1つ入るようにする */
function separator(text: string, header: string): string {
  if (text.trim() === "") {
    return `${header}\n`;
  }
  if (/\n[ \t]*\r?\n$/.test(text)) {
    return "";
  }
  return text.endsWith("\n") ? "\n" : "\n\n";
}

async function exists(uri: vscode.Uri): Promise<boolean> {
  try {
    await vscode.workspace.fs.stat(uri);
    return true;
  } catch (error) {
    if (error instanceof vscode.FileSystemError && error.code === "FileNotFound") {
      return false;
    }
    throw error;
  }
}
