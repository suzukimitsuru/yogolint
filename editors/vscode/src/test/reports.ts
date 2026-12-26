// 「問題」パネルに出た yogolint の報告を調べる、テストに共通の関数
import * as vscode from "vscode";

const WAIT_MS = 30_000;

export function reported(uri: vscode.Uri): vscode.Diagnostic[] {
  return vscode.languages.getDiagnostics(uri).filter((diagnostic) => diagnostic.source === "yogolint");
}

export function code(diagnostic: vscode.Diagnostic): string {
  const value = diagnostic.code;
  return String(typeof value === "object" ? value.value : value);
}

/** 報告が条件に合うまで待つ */
export async function waitFor(uri: vscode.Uri, matches: (diagnostics: vscode.Diagnostic[]) => boolean): Promise<vscode.Diagnostic[]> {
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
