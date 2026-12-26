// VS Code を起動して拡張のテストを行う。手元でビルドした言語サーバー(target/debug/yogolint)を使う。
// 別の実行ファイルを使うには、環境変数 YOGOLINT_SERVER にパスを書く。

import * as fs from "fs";
import * as os from "os";
import * as path from "path";
import { runTests } from "@vscode/test-electron";

async function main(): Promise<void> {
  const extensionDevelopmentPath = path.resolve(__dirname, "../..");
  const executable = process.platform === "win32" ? "yogolint.exe" : "yogolint";
  const server = process.env.YOGOLINT_SERVER ?? path.resolve(extensionDevelopmentPath, "../../target/debug", executable);
  if (!fs.existsSync(server)) {
    throw new Error(`言語サーバーが無い: ${server}(cargo build -p yogolint で作る)`);
  }
  // テストのたびに新しいワークスペースを作る。拡張の設定で、使う言語サーバーを指定する
  const workspace = fs.mkdtempSync(path.join(os.tmpdir(), "yogolint-vscode-"));
  fs.mkdirSync(path.join(workspace, "src"));
  fs.mkdirSync(path.join(workspace, ".vscode"));
  // ドメイン辞書のフォルダは先に作る。Linux の VS Code はフォルダができてから見張り始めるので、
  // フォルダと辞書を同時に作ると、辞書ができたことを知らせない時がある
  fs.mkdirSync(path.join(workspace, ".yogolint", "dicts"), { recursive: true });
  fs.writeFileSync(path.join(workspace, "src", "lib.rs"), "fn load() {}\n");
  fs.writeFileSync(path.join(workspace, "src", "view.tsx"), "export function OrderView() {\n  const orderMgr = 1;\n  return <div>{orderMgr}</div>;\n}\n");
  fs.writeFileSync(path.join(workspace, "src", "Order.java"), "class Order {\n  String name() { return \"\"; }\n  int orderMgr;\n}\n");
  fs.writeFileSync(path.join(workspace, "src", "order.py"), '@app.route("/")\ndef order_page():\n    order_mgr = 1\n    return order_mgr\n');
  fs.writeFileSync(path.join(workspace, ".vscode", "settings.json"), JSON.stringify({ "yogolint.path": server }));
  // フォルダを加えるテストは、複数のフォルダを持てるワークスペース(.code-workspace)で行う。
  // フォルダ1つだけを開いた VS Code にフォルダを加えると、拡張が起動し直され、テストが途切れる
  const folders = fs.mkdtempSync(path.join(os.tmpdir(), "yogolint-vscode-folders-"));
  for (const name of ["first", "second"]) {
    fs.mkdirSync(path.join(folders, name, "src"), { recursive: true });
    fs.writeFileSync(path.join(folders, name, "src", "lib.rs"), "struct OrderMgr;\nstruct ShukkaDate;\n");
  }
  fs.mkdirSync(path.join(folders, "second", ".yogolint", "dicts"), { recursive: true });
  fs.writeFileSync(
    path.join(folders, "second", ".yogolint", "dicts", "domain.toml"),
    'version = 1\nlayer = "domain"\n\n[[terms]]\nword = "shukka"\npos = "noun"\ndescription = "出荷"\n',
  );
  const workspaceFile = path.join(folders, "test.code-workspace");
  fs.writeFileSync(workspaceFile, JSON.stringify({ folders: [{ path: "first" }], settings: { "yogolint.path": server } }));
  const launch = (target: string, testFile: string) =>
    runTests({
      extensionDevelopmentPath,
      extensionTestsPath: path.resolve(__dirname, "suite"),
      extensionTestsEnv: { YOGOLINT_TEST_FILE: testFile },
      launchArgs: [target, "--disable-extensions", "--disable-workspace-trust"],
    });
  try {
    await launch(workspace, "diagnostics.test.js");
    await launch(workspaceFile, "folders.test.js");
  } finally {
    fs.rmSync(workspace, { recursive: true, force: true });
    fs.rmSync(folders, { recursive: true, force: true });
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
