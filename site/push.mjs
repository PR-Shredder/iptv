// Stuurt een pakket in stukken naar Test: node site/push.mjs <daylit-push.mjs> <site> <map>
// daylit-push.mjs stuurt alles in één keer, en dat weigert Daylit boven de 120 MB.
import { createHash, createPrivateKey, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [tool, site, folder] = process.argv.slice(2);
const { buildPackage } = await import(pathToFileURL(resolve(tool)));
const key = createPrivateKey(readFileSync(`${homedir()}/.daylit/${site}.key`));
const [data, version] = buildPackage(site, folder);
const sha = createHash("sha256").update(data).digest("hex");
const api = `https://ota.ondaylit.nl/api/ota/${site}`;
console.log(`${site} ${version}: ${(data.length / 1048576).toFixed(1)} MB`);

async function post(path, body, headers) {
  const r = await fetch(`${api}/${path}`, { method: "POST", body, headers });
  return [r.status, await r.json().catch(() => ({}))];
}
for (let at = 0, tries = 0; at < data.length; ) {
  const [status, answer] = await post("upload-part", data.subarray(at, at + 4 * 1048576),
    { "X-Upload-Sha256": sha, "X-Upload-Offset": String(at), "Content-Type": "application/octet-stream" }).catch((e) => [0, { error: e.message }]);
  if ((status === 200 || status === 409) && answer.have > at) { at = answer.have; tries = 0; continue; }
  if (++tries > 5) throw new Error(answer.error || `HTTP ${status}`);
  if (status === 409 && typeof answer.have === "number") at = answer.have;
  await new Promise((done) => setTimeout(done, 3000));
}
const form = new FormData();
form.set("version", version);
form.set("sha256", sha);
form.set("sig", sign(null, Buffer.from(sha), key).toString("base64"));
let status, answer;
for (let tries = 0; tries < 6; tries++) {
  [status, answer] = await post("upload-finish", form).catch((e) => [503, { error: e.message }]);
  if (status < 500) break;
  console.log(`Nog niet aangenomen (${status}), opnieuw over 10 seconden`);
  await new Promise((done) => setTimeout(done, 10000));
}
if (status >= 300 || !answer.id) throw new Error(answer.error || `HTTP ${status}`);
console.log(`Accepted (${answer.id}); hoe het afloopt: ${api}/upload/${answer.id}`);
