// yogolint の VSCode 拡張。`yogolint lsp` を起動する薄いクライアント。検査は全て言語サーバーに任せる。
// 検査の設定は yogolint.toml を言語サーバーと共有し、拡張の設定は有効・無効と実行ファイルのパスだけにする。

import * as fs from "fs";
import * as path from "path";
import * as vscode from "vscode";
import { BaselineCounts, confirmBaseline } from "./baseline";
import { addTerm, isDomainDictionary } from "./dictionary";
import { pickUnknownWord, UnknownWord } from "./words";
import { FileChangeType, DidChangeWatchedFilesNotification, LanguageClient, LanguageClientOptions, ServerOptions } from "vscode-languageclient/node";

let client: LanguageClient | undefined;
let output: vscode.LogOutputChannel | undefined;

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  output = vscode.window.createOutputChannel("yogolint", { log: true });
  context.subscriptions.push(output);
  context.subscriptions.push(
    vscode.workspace.onDidChangeConfiguration(async (event) => {
      if (event.affectsConfiguration("yogolint")) {
        await stop();
        await start(context);
      }
    }),
  );
  // 言語サーバーが出す、未知語のクイックフィックスから呼ばれる
  context.subscriptions.push(vscode.commands.registerCommand("yogolint.addTerm", addTerm));
  context.subscriptions.push(
    vscode.workspace.onDidSaveTextDocument(async (document) => {
      // Linux では、`.yogolint/` フォルダと辞書を続けて作ると、VS Code の監視が辞書を見逃すことがある
      if (isDomainDictionary(document.uri) && client?.isRunning()) {
        await client.sendNotification(DidChangeWatchedFilesNotification.type, {
          changes: [{ uri: document.uri.toString(), type: FileChangeType.Changed }],
        });
      }
    }),
  );
  context.subscriptions.push(vscode.commands.registerCommand("yogolint.checkWorkspace", checkWorkspace));
  context.subscriptions.push(vscode.commands.registerCommand("yogolint.listUnknownWords", listUnknownWords));
  context.subscriptions.push(vscode.commands.registerCommand("yogolint.recordBaseline", recordBaseline));
  await start(context);
}

export async function deactivate(): Promise<void> {
  await stop();
}

/** ワークスペースの全てのファイルを検査し、件数の要約を知らせて返す */
async function checkWorkspace(): Promise<string | undefined> {
  const response = await request<{ message: string | null }>("yogolint/checkWorkspace", "ワークスペースを検査している");
  // 設定を読めなければ、言語サーバーが理由を知らせている
  if (response === undefined || response.message === null) {
    return undefined;
  }
  const open = "「問題」パネルを開く";
  void vscode.window.showInformationMessage(`yogolint: ${response.message}`, open).then((selected) => {
    if (selected === open) {
      void vscode.commands.executeCommand("workbench.actions.view.problems");
    }
  });
  return response.message;
}

/** ワークスペースの未知語を一覧し、選んだ語をドメイン辞書に加える */
async function listUnknownWords(): Promise<void> {
  const response = await request<{ words: UnknownWord[] | null }>("yogolint/unknownWords", "未知語を集めている");
  if (response === undefined || response.words === null) {
    return;
  }
  if (response.words.length === 0) {
    void vscode.window.showInformationMessage("yogolint: 未知語は無い");
    return;
  }
  await pickUnknownWord(response.words);
}

/** 件数を確かめてもらってから、ベースラインを記録する。記録した結果の文を返す */
async function recordBaseline(): Promise<string | undefined> {
  const changes = await request<{ baselines: BaselineCounts[] | null }>("yogolint/baselineChanges", "ベースラインと比べている");
  const confirmed = await confirmBaseline(changes?.baselines ?? []);
  if (confirmed === undefined) {
    return undefined;
  }
  const response = await request<{ message: string }>("yogolint/recordBaseline", "ベースラインを記録している", confirmed);
  if (response !== undefined) {
    void vscode.window.showInformationMessage(`yogolint: ${response.message}`);
  }
  return response?.message;
}

/** 進み具合を出しながら言語サーバーに頼む。頼めなければ、理由を知らせて undefined を返す */
async function request<Result>(method: string, title: string, params?: object): Promise<Result | undefined> {
  const running = client;
  if (!running?.isRunning()) {
    void vscode.window.showWarningMessage("yogolint が動いていない。設定 yogolint.enable を確かめる");
    return undefined;
  }
  try {
    return await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: `yogolint: ${title}` }, () =>
      params === undefined ? running.sendRequest<Result>(method) : running.sendRequest<Result>(method, params),
    );
  } catch (error) {
    void vscode.window.showErrorMessage(`yogolint: ${error instanceof Error ? error.message : error}`);
    return undefined;
  }
}

async function start(context: vscode.ExtensionContext): Promise<void> {
  const settings = vscode.workspace.getConfiguration("yogolint");
  if (!settings.get<boolean>("enable", true)) {
    return;
  }
  const command = serverPath(context, settings.get<string>("path", ""));
  if (command === undefined) {
    return;
  }
  const serverOptions: ServerOptions = { command, args: ["lsp"] };
  const clientOptions: LanguageClientOptions = {
    // 言語サーバーが対応する言語。言語を足したらここにも足す
    documentSelector: [
      { scheme: "file", language: "rust" },
      { scheme: "file", language: "typescript" },
      { scheme: "file", language: "typescriptreact" },
      { scheme: "file", language: "python" },
      { scheme: "file", language: "java" },
    ],
    outputChannel: output,
    initializationOptions: { addTermCommand: true },
  };
  client = new LanguageClient("yogolint", "yogolint", serverOptions, clientOptions);
  try {
    await client.start();
  } catch (error) {
    client = undefined;
    void vscode.window.showErrorMessage(`yogolint の言語サーバーを起動できない(${command}): ${error}`);
  }
}

async function stop(): Promise<void> {
  const running = client;
  client = undefined;
  if (running !== undefined) {
    await running.stop();
  }
}

/** 設定のパス、拡張に同梱の実行ファイル、PATH の yogolint の順に探す */
function serverPath(context: vscode.ExtensionContext, configured: string): string | undefined {
  if (configured !== "") {
    if (!fs.existsSync(configured)) {
      void vscode.window.showErrorMessage(`yogolint.path の実行ファイルが無い: ${configured}`);
      return undefined;
    }
    return configured;
  }
  const executable = process.platform === "win32" ? "yogolint.exe" : "yogolint";
  const bundled = path.join(context.extensionPath, "server", executable);
  return fs.existsSync(bundled) ? bundled : "yogolint";
}
