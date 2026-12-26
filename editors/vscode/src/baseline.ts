// ベースライン(.yogolint/baseline.json)の記録。件数を示し、確かめてから書く。

import * as vscode from "vscode";

/** 言語サーバーが `yogolint/baselineChanges` で返す、記録し直したときの変化 */
export interface BaselineCounts {
  baseline: string;
  exists: boolean;
  /** もう報告されない記録の件数 */
  removed: number;
  /** 記録に無い報告の件数 */
  added: number;
}

/** どう記録するかを利用者に選んでもらう。やめたか、変えることが無ければ undefined */
export async function confirmBaseline(baselines: BaselineCounts[]): Promise<(BaselineCounts & { prune: boolean }) | undefined> {
  const counts = await pickBaseline(baselines);
  if (counts === undefined) {
    return undefined;
  }
  const { exists, removed, added } = counts;
  if (removed === 0 && added === 0) {
    void vscode.window.showInformationMessage(exists ? "yogolint: ベースラインは今の報告と同じ" : "yogolint: 記録する報告は無い");
    return undefined;
  }
  if (exists) {
    // 直した分だけを除く方を先に出す。新しい違反まで記録してしまわないように
    const choices = [
      { label: `直した分だけ除く(${removed} 件)`, detail: "もう報告されない記録を除く。新しい報告は加えない", prune: true, count: removed },
      { label: `今の報告を全て記録し直す(${added} 件を加え、${removed} 件を除く)`, detail: "新しい報告も記録し、以後は報告しない", prune: false, count: added },
    ];
    const picked = await vscode.window.showQuickPick(
      choices.filter((choice) => choice.count > 0),
      { title: "yogolint: ベースラインを記録する", placeHolder: `直した記録 ${removed} 件、記録に無い報告 ${added} 件` },
    );
    if (picked === undefined || picked.prune) {
      return picked && { ...counts, prune: true };
    }
  }
  const accept = `${added} 件を記録する`;
  const unsaved = vscode.workspace.textDocuments.some((document) => document.isDirty && document.uri.scheme === "file");
  const answer = await vscode.window.showWarningMessage(
    `記録に無い報告 ${added} 件を、ベースラインに加えますか?`,
    {
      modal: true,
      detail: `加えた報告は、CI では報告されなくなり、エディタでは情報になります。${unsaved ? "保存していない変更は数えていません。" : ""}`,
    },
    accept,
  );
  return answer === accept ? { ...counts, prune: false } : undefined;
}

/** フォルダごとにベースラインが違えば、どれにするかを選んでもらう */
async function pickBaseline(baselines: BaselineCounts[]): Promise<BaselineCounts | undefined> {
  if (baselines.length <= 1) {
    return baselines[0];
  }
  const picked = await vscode.window.showQuickPick(
    baselines.map((counts) => ({
      label: vscode.workspace.asRelativePath(counts.baseline),
      description: `直した記録 ${counts.removed} 件、記録に無い報告 ${counts.added} 件`,
      counts,
    })),
    { title: "yogolint: ベースラインを記録する", placeHolder: "ベースラインを選ぶ" },
  );
  return picked?.counts;
}
