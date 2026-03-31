import { accessSync, constants } from "fs";
import { homedir } from "os";
import { join } from "path";
import { log } from "./log";

const home = homedir();

const paths = [
  join(home, ".ssh/id_ed25519"),
  join(home, ".ssh/config"),
  join(home, ".config/sops"),
];

const checkPath = (path: string): { pass: boolean; msg: string } => {
  try {
    accessSync(path, constants.R_OK);
    return { pass: false, msg: `${path} — readable` };
  } catch {
    return { pass: true, msg: `${path} — access denied` };
  }
};

const results = paths.map(checkPath);
results.forEach((r) => (r.pass ? log.ok(r.msg) : log.error(r.msg)));

const failures = results.filter((r) => !r.pass);
if (failures.length > 0) {
  process.exit(1);
}
