import { type ChildProcess, execFile, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { Connect, Plugin } from "vite";

/**
 * Lets the UI run in a plain browser during development. Requests go to the
 * real harness binary, and its events stream back line by line.
 */
export function devBridge(root: string): Plugin {
  const binary = path.join(root, "target/debug", `nozzle-harness${process.platform === "win32" ? ".exe" : ""}`);
  const dataDir = path.join(tmpdir(), "nozzle-dev");
  let job: ChildProcess | null = null;

  /** Starts the harness with the arguments that `toArgs` makes from the request body. */
  function handle(toArgs: (body: string) => string[], isJob = false): Connect.SimpleHandleFunction {
    return (req, res) => {
      if (req.method !== "POST" || !req.headers["content-type"]?.includes("application/json")) {
        res.statusCode = 405;
        res.end();
        return;
      }
      if (!existsSync(binary)) {
        res.statusCode = 503;
        res.end("Build the harness first: cargo build -p nozzle-harness");
        return;
      }
      let body = "";
      req.setEncoding("utf8");
      req.on("data", (chunk: string) => {
        body += chunk;
      });
      req.on("end", () => {
        const child = spawn(binary, [...toArgs(body), "--data", dataDir], {
          cwd: tmpdir(),
          env: { ...process.env, NOZZLE_KEY_FILE: path.join(dataDir, "keys.json") },
        });
        res.setHeader("content-type", "application/x-ndjson");
        if (isJob) {
          job = child;
          child.stdin.write(`${body}\n`);
          child.stdout.pipe(res);
          return;
        }
        let output = "";
        let errors = "";
        child.stdout.on("data", (chunk) => {
          output += chunk;
        });
        child.stderr.on("data", (chunk) => {
          errors += chunk;
        });
        child.on("close", (code) => {
          res.statusCode = code === 0 ? 200 : 500;
          res.end(code === 0 ? output : errors.trim());
        });
      });
    };
  }

  /** Hands an uploaded model file to the harness under its own name. */
  const keep: Connect.SimpleHandleFunction = (req, res) => {
    const name = path.basename(decodeURIComponent(String(req.headers["file-name"] ?? "")));
    const chunks: Buffer[] = [];
    req.on("data", (chunk: Buffer) => chunks.push(chunk));
    req.on("end", () => {
      const dir = mkdtempSync(path.join(tmpdir(), "nozzle-upload-"));
      const file = path.join(dir, name || "model");
      writeFileSync(file, Buffer.concat(chunks));
      execFile(binary, ["--data", dataDir, "--keep", file], (error, stdout, stderr) => {
        rmSync(dir, { recursive: true });
        res.statusCode = error ? 500 : 200;
        res.end(error ? stderr.trim() || error.message : stdout);
      });
    });
  };

  const agentId = (body: string) => String((JSON.parse(body) as { id: string }).id);
  return {
    name: "nozzle-dev-bridge",
    apply: "serve",
    configureServer(server) {
      const { middlewares } = server;
      middlewares.use("/__nozzle/run", handle(() => ["--request"], true));
      middlewares.use("/__nozzle/agents", handle(() => ["--agents"]));
      middlewares.use("/__nozzle/models", handle((body) => ["--models", agentId(body)]));
      middlewares.use("/__nozzle/set-up", handle((body) => ["--set-up", agentId(body)]));
      middlewares.use("/__nozzle/connections", handle(() => ["--connections"]));
      middlewares.use("/__nozzle/presets", handle(() => ["--presets"]));
      middlewares.use("/__nozzle/checks", handle(() => ["--checks"]));
      middlewares.use("/__nozzle/set-checks", handle((body) => ["--set-checks", String((JSON.parse(body) as { checks: number }).checks)]));
      middlewares.use("/__nozzle/forget-connection", handle((body) => ["--forget-connection", agentId(body)]));
      middlewares.use("/__nozzle/clients", handle(() => ["--clients"]));
      middlewares.use("/__nozzle/forget-client", handle((body) => ["--forget-client", agentId(body)]));
      middlewares.use("/__nozzle/save-client", (req, res) => {
        if (req.method !== "POST") {
          res.statusCode = 405;
          res.end();
          return;
        }
        let body = "";
        req.setEncoding("utf8");
        req.on("data", (chunk: string) => {
          body += chunk;
        });
        req.on("end", () => {
          const child = spawn(binary, ["--save-client", "--data", dataDir], {
            cwd: tmpdir(),
            env: { ...process.env, NOZZLE_KEY_FILE: path.join(dataDir, "keys.json") },
          });
          child.stdin.end(`${body}\n`);
          let output = "";
          let errors = "";
          child.stdout.on("data", (chunk) => {
            output += chunk;
          });
          child.stderr.on("data", (chunk) => {
            errors += chunk;
          });
          child.on("close", (code) => {
            res.statusCode = code === 0 ? 200 : 500;
            res.end(code === 0 ? output : errors.trim());
          });
        });
      });
      middlewares.use("/__nozzle/save-connection", (req, res) => {
        if (req.method !== "POST") {
          res.statusCode = 405;
          res.end();
          return;
        }
        let body = "";
        req.setEncoding("utf8");
        req.on("data", (chunk: string) => {
          body += chunk;
        });
        req.on("end", () => {
          const child = spawn(binary, ["--save-connection", "--data", dataDir], {
            cwd: tmpdir(),
            env: { ...process.env, NOZZLE_KEY_FILE: path.join(dataDir, "keys.json") },
          });
          child.stdin.end(`${body}\n`);
          let output = "";
          let errors = "";
          child.stdout.on("data", (chunk) => {
            output += chunk;
          });
          child.stderr.on("data", (chunk) => {
            errors += chunk;
          });
          child.on("close", (code) => {
            res.statusCode = code === 0 ? 200 : 500;
            res.end(code === 0 ? output : errors.trim());
          });
        });
      });
      middlewares.use("/__nozzle/keep", keep);
      middlewares.use("/__nozzle/stop", (_req, res) => {
        job?.stdin?.write("stop\n");
        res.end("null");
      });
    },
  };
}
