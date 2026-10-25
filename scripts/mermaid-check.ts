import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { log } from "./lib/log.ts";

const renderDiagram = async (
  input: string,
  directory: string,
): Promise<void> => {
  log.info(`Checking ${input}`);
  const output = join(directory, "diagram.svg");
  const config = join(directory, "puppeteer.json");
  const child = Bun.spawn(
    [
      "mmdc",
      "--input",
      input,
      "--output",
      output,
      "--puppeteerConfigFile",
      config,
    ],
    { stdout: "inherit", stderr: "inherit" },
  );
  const exitCode = await child.exited;
  if (exitCode !== 0) throw new Error(`mermaid render failed: ${input}`);
};

const checkDiagrams = async (): Promise<void> => {
  const browser = process.env["PUPPETEER_EXECUTABLE_PATH"];
  if (!browser) throw new Error("PUPPETEER_EXECUTABLE_PATH is not set");
  const glob = new Bun.Glob("specs/**/*.mmd");
  const scanned = glob.scanSync();
  const files = Array.from(scanned).toSorted();
  const temporaryRoot = tmpdir();
  const prefix = join(temporaryRoot, "mermaid-");
  const directory = await mkdtemp(prefix);
  try {
    const config = JSON.stringify({
      executablePath: browser,
      args: ["--no-sandbox"],
    });
    const configPath = join(directory, "puppeteer.json");
    await writeFile(configPath, config);
    const initial = Promise.resolve();
    await files.reduce(
      (previous, input) => previous.then(() => renderDiagram(input, directory)),
      initial,
    );
  } finally {
    await rm(directory, { recursive: true });
  }
  log.ok("Mermaid diagrams are valid");
};

try {
  await checkDiagrams();
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);
  log.error(`mermaid: ${message}`);
  process.exitCode = 1;
}
