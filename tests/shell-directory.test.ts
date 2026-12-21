import { test } from "node:test";
import assert from "node:assert/strict";
import { shellDirectory, promptDirectory } from "../ui/shell-directory.ts";

test("shell markers yield only an absolute SFTP path on the existing connection", () => {
  assert.equal(
    shellDirectory(7, "file://host/tmp/%C3%A4%20b%23x/"),
    "/tmp/ä b#x",
  );
  assert.equal(shellDirectory(7, "file:///"), "/");
  assert.equal(shellDirectory(633, "P;Cwd=/src/a\\x3bb"), "/src/a;b");
  assert.equal(shellDirectory(633, "P;Cwd=/tmp/100%"), "/tmp/100%");
});
test("rejects malformed, ambiguous and oversized shell markers", () => {
  for (const s of [
    "file://host",
    "file:////share",
    "file:///tmp%00",
    "file:///a%0Ab",
    "file:///a%5Cb",
    "file:///tmp%",
    "https://host/file",
    "file:///tmp#abc",
    "file:///" + "ä".repeat(2048),
  ])
    assert.equal(shellDirectory(7, s), undefined);
  assert.equal(shellDirectory(633, "P;Cwd=relative"), undefined);
  assert.equal(shellDirectory(633, "P;Cwd=/tmp\\x00"), undefined);
  assert.equal(shellDirectory(133, "P;Cwd=/tmp"), undefined);
});

test("ordinary SSH prompts reveal absolute and home-relative paths", () => {
  assert.equal(promptDirectory("root@server:/var/log# "), "/var/log");
  assert.equal(promptDirectory("me@box:~$ "), ".");
  assert.equal(
    promptDirectory("(venv) user@host:~/Projects/ä b$ "),
    "./Projects/ä b",
  );
  assert.equal(promptDirectory("host:/opt/services# "), "/opt/services");
  assert.equal(promptDirectory("/# "), "/");
  assert.equal(promptDirectory("~/work% "), "./work");
});
test("commands, path fragments and ambiguous prompts cannot select a folder", () => {
  for (const line of [
    "me@box:~/src$ cd /tmp",
    "host:/srv/build # ",
    "/ # ",
    "~/work % ",
    "cd /tmp",
    "/var/log",
    "me@box:~/.../src$ ",
    "host:~other$ ",
    "host:relative$ ",
    "host:/tmp/…/x# ",
    "host:/tmp\n# ",
    "host:~//share$ ",
    "host:/tmp/../x# ",
    "foo: ~ $",
    "[root@box logs]# ",
  ])
    assert.equal(promptDirectory(line), undefined, line);
});
