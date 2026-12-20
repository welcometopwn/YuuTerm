import {
  createHash,
  createPrivateKey,
  createPublicKey,
  sign,
} from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

const file = process.argv[2];
const name = basename(file);
if (!/^YuuTerm-\d+\.\d+\.\d+-x64-setup\.exe$/.test(name))
  throw Error("Unexpected installer name");
const key = createPrivateKey({
  key: Buffer.from(readFileSync(0, "utf8").trim(), "base64"),
  type: "pkcs8",
  format: "der",
});
const pinned = readFileSync(
  new URL("../crates/yuuterm-desktop/update-key.hex", import.meta.url),
  "utf8",
).trim();
if (
  createPublicKey(key)
    .export({ format: "der", type: "spki" })
    .subarray(-32)
    .toString("hex") !== pinned
)
  throw Error("Wrong update key");
const digest = createHash("sha256").update(readFileSync(file)).digest();
const message = Buffer.concat([Buffer.from(name + "\n"), digest]);
writeFileSync(file + ".sig", sign(null, message, key), { flag: "wx" });
