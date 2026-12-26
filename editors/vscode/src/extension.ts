// yogolint の VSCode 拡張。`yogolint lsp` を起動する薄いクライアント。検査は全て言語サーバーに任せる。
// 検査の設定は yogolint.toml を言語サーバーと共有し、拡張の設定は有効・無効と実行ファイルのパスだけにする。

import * as fs from "fs";
import * as path from "path";
import * as vscode from "vscode";
import { addTerm, isDomainDictionary } from "./dictionary";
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
  await start(context);
}

export async function deactivate(): Promise<void> {
  await stop();
}

/** ワークスペースの全てのファイルを検査し、件数の要約を知らせて返す */
async function checkWorkspace(): Promise<string | undefined> {
  const running = client;
  if (!running?.isRunning()) {
    void vscode.window.showWarningMessage("yogolint が動いていない。設定 yogolint.enable を確かめる");
    return undefined;
  }
  try {
    const { message } = await vscode.window.withProgress(
      { location: vscode.ProgressLocation.Notification, title: "yogolint: ワークスペースを検査している" },
      () => running.sendRequest<{ message: string | null }>("yogolint/checkWorkspace"),
    );
    if (message === null) {
      return undefined;
    }
    const open = "「問題」パネルを開く";
    void vscode.window.showInformationMessage(`yogolint: ${message}`, open).then((selected) => {
      if (selected === open) {
        void vscode.commands.executeCommand("workbench.actions.view.problems");
      }
    });
    return message;
  } catch (error) {
    void vscode.window.showErrorMessage(`yogolint: ワークスペースを検査できない: ${error instanceof Error ? error.message : error}`);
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
