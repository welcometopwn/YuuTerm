import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { existsSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";

const [helper, report] = process.argv.slice(2);
const checks = [];
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const check = (name, passed, detail) => {
  checks.push(name);
  if (!passed) throw Error(`${name}: ${JSON.stringify(detail)}`);
};

function connect(modern) {
  const child = spawn(helper, [], { stdio: ["pipe", "pipe", "inherit"] });
  const waiting = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on("line", (line) => {
    const message = JSON.parse(line);
    waiting.get(message.id)?.(message);
    waiting.delete(message.id);
  });
  const write = (message) =>
    child.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
  const request = (method, params = {}) => {
    const id = ++next;
    if (modern)
      params._meta = {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": { name: "Test client" },
        "io.modelcontextprotocol/clientCapabilities": {},
      };
    const answer = new Promise((resolve) => waiting.set(id, resolve));
    write({ id, method, params });
    return Object.assign(answer, { id });
  };
  const call = async (name, args = {}) => {
    const { result, error } = await request("tools/call", {
      name,
      arguments: args,
    });
    if (error) throw Error(error.message);
    return { ok: !result.isError, text: result.content[0].text };
  };
  return { child, write, request, call, waiting };
}

async function run() {
  const end = Date.now() + 40000;
  while (!existsSync(helper)) {
    if (Date.now() > end) throw Error("The helper was not installed");
    await pause(100);
  }
  const client = connect(true);
  const found = await client.request("server/discover");
  check(
    "Current protocol is discovered",
    found.result?.supportedVersions?.[0] === "2026-07-28",
    found,
  );
  let sessions = await client.call("list_sessions");
  check(
    "Nothing is shared by default",
    !sessions.text.startsWith("["),
    sessions,
  );
  while (!sessions.text.startsWith("[")) {
    if (Date.now() > end) throw Error("No session was shared");
    await pause(100);
    sessions = await client.call("list_sessions");
  }
  const list = JSON.parse(sessions.text);
  check("Only the shared session is listed", list.length === 1, list);
  const { session } = list[0];
  const other = await client.call("read_terminal", {
    session: String(Number(session) + 1),
  });
  check("Other sessions stay out of reach", !other.ok, other);
  const waitForMode = async (mode) => {
    while (Date.now() < end) {
      const current = await client.call("list_sessions");
      if (JSON.parse(current.text)[0].permissions.commands === mode) return;
      await pause(100);
    }
    throw Error("Missing command mode " + mode);
  };
  for (const [tool, args] of [
    ["list_directory", {}],
    ["read_file", { path: "read me.txt" }],
    ["system_statistics", {}],
    ["run_command", { command: "fixture-run blocked" }],
  ]) {
    const result = await client.call(tool, { session, ...args });
    check(
      tool + " is blocked for terminal-only access",
      !result.ok && result.text.includes("disabled"),
      result,
    );
  }
  const terminal = await client.call("read_terminal", { session });
  check(
    "The terminal is readable",
    terminal.ok && terminal.text.includes("Ready"),
    terminal,
  );
  await waitForMode("bypass");
  const bypass = await client.call("run_command", {
    session,
    command: "fixture-run bypass",
  });
  check(
    "Bypass works without a first approval",
    bypass.ok && bypass.text.includes("bypass"),
    bypass,
  );
  await waitForMode("ask");
  const folder = await client.call("list_directory", { session });
  check(
    "The home folder is listed",
    folder.ok && folder.text.includes("read me.txt"),
    folder,
  );
  const { path } = JSON.parse(folder.text);
  const file = await client.call("read_file", {
    session,
    path: `${path}/read me.txt`,
  });
  check("A file is readable", file.ok && file.text.includes("bytes"), file);
  const stats = await client.call("system_statistics", { session });
  check("Statistics are readable", stats.text.includes("fixture-host"), stats);
  const allowed = await client.call("run_command", {
    session,
    command: "fixture-run allowed",
  });
  check(
    "An allowed command returns output and exit code",
    allowed.ok && allowed.text === "Exit code: 3\n\nallowed and a warning",
    allowed,
  );
  const denied = await client.call("run_command", {
    session,
    command: "fixture-run denied",
  });
  check(
    "A denied command does not run",
    !denied.ok && denied.text.includes("denied this command"),
    denied,
  );
  const hidden = await client.call("run_command", {
    session,
    command: "fixture-run \u202ehidden",
  });
  check("Hidden characters are refused", !hidden.ok, hidden);
  const stopped = client.request("tools/call", {
    name: "run_command",
    arguments: { session, command: "fixture-run cancelled" },
  });
  await pause(1500);
  client.write({
    method: "notifications/cancelled",
    params: { requestId: stopped.id },
  });
  const always = await client.call("run_command", {
    session,
    command: "fixture-run always",
  });
  check("The session is allowed", always.ok, always);
  check("A cancelled call gets no answer", client.waiting.has(stopped.id));
  const direct = await client.call("run_command", {
    session,
    command: "fixture-run direct",
  });
  check("Later commands run directly", direct.ok, direct);
  const running = await client.call("run_command", {
    session,
    command: "fixture-run hang",
  });
  check(
    "Stop sharing ends a running command",
    !running.ok && running.text.includes("stopped sharing"),
    running,
  );
  const gone = await client.call("read_terminal", { session });
  check("Access ends with sharing", !gone.ok, gone);
  const earlier = connect(false);
  const hello = await earlier.request("initialize", {
    protocolVersion: "2025-06-18",
    clientInfo: { name: "Earlier client" },
    capabilities: {},
  });
  check(
    "Earlier clients connect",
    hello.result?.protocolVersion === "2025-06-18",
    hello,
  );
  const empty = await earlier.call("list_sessions");
  check("Earlier clients reach YuuTerm", empty.ok, empty);
  const exits = [client, earlier].map(
    ({ child }) => new Promise((r) => child.once("exit", r)),
  );
  client.child.stdin.end();
  earlier.child.stdin.end();
  await Promise.race([
    Promise.all(exits),
    pause(3000).then(() => {
      throw Error("The helper did not exit");
    }),
  ]);
  checks.push("The helper exits with its client");
  await new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(Error("Chat request did not complete")),
      24000,
    );
    let calls = 0;
    const server = createServer(async (req, res) => {
      try {
        if (
          req.method === "GET" &&
          req.url === "/v1/models" &&
          !req.headers.authorization
        ) {
          res.end(
            JSON.stringify({ data: [{ id: "fixture" }, { id: "alternate" }] }),
          );
          return;
        }
        if (
          req.method !== "POST" ||
          req.url !== "/v1/chat/completions" ||
          req.headers.authorization
        )
          throw Error("Unexpected chat endpoint or credentials");
        let body = "";
        for await (const part of req) {
          body += part;
          if (body.length > 64000) throw Error("Chat payload too large");
        }
        const { messages, model } = JSON.parse(body);
        const prompt = messages[0].content;
        if (model !== "fixture" || !prompt.includes("fixture-run allowed"))
          throw Error("Missing test question");
        calls++;
        if (calls === 2 && !prompt.includes("allowed and a warning"))
          throw Error("Command output missing from follow-up");
        if (calls === 2)
          await new Promise((resolve) => setTimeout(resolve, 600));
        const content =
          calls === 1
            ? JSON.stringify({
                tool: "run_command",
                arguments: { session, command: "fixture-run allowed" },
              })
            : "The fixture returned exit code 3 and a warning.";
        res.end(JSON.stringify({ choices: [{ message: { content } }] }));
        if (calls === 2) {
          clearTimeout(timer);
          server.close();
          resolve();
        }
      } catch (e) {
        res.writeHead(400).end();
        reject(e);
      }
    });
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () =>
      writeFileSync(report + ".port", String(server.address().port)),
    );
  });
  checks.push(
    "Loopback chat uses an approved SSH command and sends its result back",
  );
}

run()
  .then(() => writeFileSync(report, JSON.stringify({ passed: true, checks })))
  .catch((e) => {
    writeFileSync(
      report,
      JSON.stringify({ passed: false, checks, error: String(e) }),
    );
    process.exitCode = 1;
  })
  .finally(() => setTimeout(() => process.exit(), 100));
