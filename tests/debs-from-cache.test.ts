// CI's system package cache: a cached .deb reaches apt only when its hash matches the signed index
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, writeFileSync, readdirSync, symlinkSync, chmodSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = new URL("../.github/scripts/debs-from-cache.sh", import.meta.url).pathname;
const sha = (alg: string, text: string) => createHash(alg).update(text).digest("hex");

test("only cached .deb files whose hash matches apt's index are used", () => {
  const dir = mkdtempSync(join(tmpdir(), "aw-debs-"));
  try {
    const cache = join(dir, "cache");
    const archives = join(dir, "archives");
    execFileSync("mkdir", ["-p", cache]);
    writeFileSync(join(cache, "good_1_amd64.deb"), "good");
    writeFileSync(join(cache, "good512_1_amd64.deb"), "good512");
    writeFileSync(join(cache, "tampered_1_amd64.deb"), "evil");
    writeFileSync(join(cache, "weak_1_amd64.deb"), "weak");
    writeFileSync(join(dir, "elsewhere.deb"), "link");
    symlinkSync(join(dir, "elsewhere.deb"), join(cache, "link_1_amd64.deb"));
    // what `apt-get install --print-uris` prints: 'uri' file size hash
    const lines = [
      `'http://m/good_1_amd64.deb' good_1_amd64.deb 4 SHA256:${sha("sha256", "good")}`,
      `'http://m/good512_1_amd64.deb' good512_1_amd64.deb 7 SHA512:${sha("sha512", "good512")}`,
      `'http://m/tampered_1_amd64.deb' tampered_1_amd64.deb 4 SHA256:${sha("sha256", "good")}`,
      `'http://m/weak_1_amd64.deb' weak_1_amd64.deb 4 MD5Sum:${sha("md5", "weak")}`,
      `'http://m/link_1_amd64.deb' link_1_amd64.deb 4 SHA256:${sha("sha256", "link")}`,
      `'http://m/missing_1_amd64.deb' missing_1_amd64.deb 4 SHA256:${sha("sha256", "x")}`,
    ];
    const apt = join(dir, "apt-get");
    writeFileSync(apt, `#!/bin/sh\ncat <<'END'\n${lines.join("\n")}\nEND\n`);
    chmodSync(apt, 0o755);
    const out = execFileSync("bash", [script, cache, archives, "pkg"], { env: { ...process.env, APT_GET: apt }, encoding: "utf8" });
    assert.equal(out.trim(), "6 .deb files needed, 2 taken from the cache after a hash check");
    assert.deepEqual(readdirSync(archives).sort(), ["good512_1_amd64.deb", "good_1_amd64.deb", "partial"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
