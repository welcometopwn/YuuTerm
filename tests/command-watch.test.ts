import { test } from "node:test";
import assert from "node:assert/strict";
import {
  CommandWatch,
  completionText,
  inputPrompt,
  isFocusReport,
} from "../ui/command-watch.ts";

test("shell markers report duration and exit code exactly once", () => {
  const c = new CommandWatch();
  c.marker("C", 500, 30);
  assert.equal(c.output("user@host:~$ ", 31000, 30), undefined);
  assert.equal(
    completionText(c.marker("D;1", 63500, 30)!),
    "Command finished in 1m 3s · Exit 1",
  );
  assert.equal(c.marker("A", 64000, 30), undefined);
});
test("short, disabled and reset commands do not notify", () => {
  const c = new CommandWatch();
  c.marker("C", 0, 30);
  assert.equal(c.marker("D;0", 29999, 30), undefined);
  c.marker("C", 0, 30);
  assert.equal(c.marker("D", 30000, 0), undefined);
  c.marker("C", 0, 30);
  c.reset();
  assert.equal(c.marker("D;0", 30000, 30), undefined);
});
test("recognizes returning prompts without using pauses or retaining command text", () => {
  for (const line of [
    "demo@test:~$ ",
    "root@test:~# ",
    "PS C:\\Users\\demo> ",
    "C:\\> ",
    "host % ",
  ]) {
    const c = new CommandWatch();
    c.submitted(line + "sleep 30", 0);
    assert.equal(c.output("still running", 40000, 30), undefined);
    assert.equal(c.output(line, 41000, 30)?.seconds, 41);
    assert.equal(c.output(line, 42000, 30), undefined);
  }
});
test("ordinary output and an empty prompt never start a command", () => {
  const c = new CommandWatch();
  for (const line of ["Password: ", "demo$ ", "Press Enter"]) {
    c.submitted(line, 0);
    assert.equal(c.waitingForPrompt, false);
  }
});

test("questions that wait for typed input are recognized", () => {
  for (const line of [
    "[sudo] password for me: ",
    "Enter passphrase for key '/home/me/.ssh/id_ed25519': ",
    "Passwort: ",
    "Verification code: ",
    "login: ",
    "Do you want to continue? [Y/n] ",
    "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
    "Remove 3 packages? (y/N) ",
    "Overwrite existing file?",
    "Press ENTER to continue",
    "Möchten Sie fortfahren? [J/n] ",
  ])
    assert.equal(inputPrompt(line), true, line);
});
test("shell prompts and ordinary output are not questions", () => {
  for (const line of [
    "",
    "me@box:~$ ",
    "root@server:/var/log# ",
    "PS C:\\Users\\me> ",
    ">>> ",
    "Password changed successfully",
    "Reading package lists... Done",
    "why?",
    "x".repeat(600) + " password: ",
  ])
    assert.equal(inputPrompt(line), false, line);
});

test("only terminal focus reports preserve a pending prompt", () => {
  for (const data of ["\x1b[I", "\x1b[O"])
    assert.equal(isFocusReport(data), true);
  for (const data of ["\r", "y", "\x1b[A", "\x1b[Oyes"])
    assert.equal(isFocusReport(data), false);
});
