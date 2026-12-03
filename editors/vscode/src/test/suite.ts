// VS Code の中で動くテストの入口
import * as path from "path";
import Mocha from "mocha";

export function run(): Promise<void> {
  const mocha = new Mocha({ ui: "tdd", timeout: 60_000, color: true });
  mocha.addFile(path.resolve(__dirname, "diagnostics.test.js"));
  return new Promise((resolve, reject) => {
    mocha.run((failures) => (failures > 0 ? reject(new Error(`${failures} 件のテストが失敗した`)) : resolve()));
  });
}
