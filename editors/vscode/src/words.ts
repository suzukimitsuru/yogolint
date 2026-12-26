// 未知語の一覧。選んだ語をドメイン辞書に加える。

import * as vscode from "vscode";
import { addTerm, NewTerm } from "./dictionary";

/** 言語サーバーが `yogolint/unknownWords` で返す語 */
export interface UnknownWord {
  word: string;
  count: number;
  /** 最初に見つかった識別子と、その場所 */
  example: string;
  uri: string;
  range: { start: { line: number; character: number }; end: { line: number; character: number } };
  /** 選べる品詞と、そのときに加える項目 */
  terms: { label: string; term: NewTerm }[];
}

/** 出現回数の多い順に並んだ未知語から選び、品詞を選んで辞書に加える */
export async function pickUnknownWord(words: UnknownWord[]): Promise<void> {
  let word: UnknownWord | undefined;
  while ((word = await pickWord(words, word)) !== undefined) {
    const picked = await vscode.window.showQuickPick(
      word.terms.map(({ label, term }) => ({ label, term })),
      { title: `${word.word} をドメイン辞書に加える`, placeHolder: "品詞を選ぶ(Esc で一覧に戻る)" },
    );
    if (picked !== undefined) {
      await addTerm(picked.term);
      return;
    }
  }
}

function pickWord(words: UnknownWord[], active: UnknownWord | undefined): Promise<UnknownWord | undefined> {
  const openExample: vscode.QuickInputButton = { iconPath: new vscode.ThemeIcon("go-to-file"), tooltip: "例を開く" };
  const items = words.map((word) => ({
    label: word.word,
    description: `${word.count} 回`,
    detail: `例: ${word.example}(${vscode.workspace.asRelativePath(vscode.Uri.parse(word.uri))}:${word.range.start.line + 1})`,
    buttons: [openExample],
    word,
  }));
  const picker = vscode.window.createQuickPick<(typeof items)[number]>();
  picker.title = `yogolint: 未知語 ${words.length} 語`;
  picker.placeholder = "ドメイン辞書に加える語を選ぶ。略語や誤字なら、名前の方を直す";
  picker.matchOnDetail = true;
  picker.items = items;
  if (active !== undefined) {
    // 品詞の選択から戻ったとき。空の配列を入れると、先頭の語も選ばれていない状態になる
    picker.activeItems = items.filter((item) => item.word === active);
  }
  return new Promise((resolve) => {
    picker.onDidAccept(() => {
      const [selected] = picker.selectedItems;
      // 絞り込みで1語も残っていなければ、一覧を開いたままにする
      if (selected !== undefined) {
        resolve(selected.word);
        picker.hide();
      }
    });
    picker.onDidTriggerItemButton(async ({ item }) => {
      picker.hide();
      const { start, end } = item.word.range;
      await vscode.window.showTextDocument(vscode.Uri.parse(item.word.uri), {
        selection: new vscode.Range(start.line, start.character, end.line, end.character),
      });
    });
    picker.onDidHide(() => {
      resolve(undefined);
      picker.dispose();
    });
    picker.show();
  });
}
