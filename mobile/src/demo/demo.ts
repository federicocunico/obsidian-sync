// Demo mode (`?demo`, development server only): the real app on an in-memory Dropbox with invented
// notes. `demo=welcome` starts without a login; `demo=offline` cuts the connection after the first
// sync; `demo=conflict` makes a conflict.
import { Model } from "../app/model";
import { Db } from "../store/db";
import { FAKE_ACCOUNT, FakeDropbox } from "./fakedropbox";

/** Must never be in a build: checked by dist.test.ts. */
export const DEMO_MARKER = "om-phone-demo-51c9";

const V = "/Obsidian/Field notes";

const TOUR = `---
tags: [birds, spring]
place: "[[Mill pond]]"
visited: 2026-04-18
done: false
---
Three hours along the water, with a light wind from the west. Most of the reed bed is still brown, but the #warblers are back.

## To do before the next visit

- [x] Clean the lens
- [ ] Ask the owner about the [[Mill pond|pond gate]]
- [ ] Print the map
	- [x] Mark the two hides
	- [ ] Add the new path

> [!tip] Best light
> Stand on the **east** side before nine. The sun is behind you and the hide is empty.

![[heron.svg|320]]

| Species | Count | Where |
| --- | ---: | --- |
| Grey heron | 2 | East bank |
| Reed warbler | 11 | Reed bed |
| Kingfisher | 1 | Mill race |

The density of nests follows $d = \\frac{n}{A}$, so for the whole area:

$$\\hat{N} = \\frac{n_1 \\, n_2}{m_2}$$

\`\`\`python
def estimate(first, second, marked):
    # Lincoln-Petersen
    return first * second / marked
\`\`\`

![[Mill pond#Access]]

The full survey is in ![[survey.pdf]] and the call I recorded is here:

![[call.wav]]

A note that does not exist yet: [[Autumn plan]]. A claim that needs a source.[^1]

[^1]: County atlas, second edition.
`;

const POND = `# Mill pond

A pond of about two hectares, fed by the old mill race.

## Access

The gate on the north side is open from **April to October**. In winter, ask at the farm.

## Wildlife

Seen here: [[2026-04-18 Walk]].
`;

const HERON = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 400"><rect width="640" height="400" fill="#cfe3df"/><rect y="270" width="640" height="130" fill="#8fb8b0"/><path d="M330 330V210c0-40-46-46-46-92 0-26 18-42 40-42 16 0 26 8 32 18l52 12-54 6c-6 14-24 18-24 34 0 26 60 40 74 92 6 24-6 44-30 44z" fill="#3f5a63"/><path d="M340 280v80M364 280v80" stroke="#c98a3d" stroke-width="6"/><path d="M60 270c10-60 6-110 0-150M90 270c4-50 14-90 26-120M560 270c-6-70 0-120 10-160M590 270c0-40-10-90-20-110" stroke="#5f7d4f" stroke-width="6" fill="none"/></svg>`;

/** A PDF with two pages, written by hand. */
function pdf(): Uint8Array<ArrayBuffer> {
  const page = (t: string) => `BT /F1 28 Tf 60 700 Td (${t}) Tj 0 -40 Td /F1 14 Tf (Invented data, for the demo only.) Tj ET`;
  const streams = [page("Spring survey"), page("Table of counts")];
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [4 0 R 6 0 R] /Count 2 >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ...streams.flatMap((s, i) => [
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents ${5 + i * 2} 0 R /Resources << /Font << /F1 3 0 R >> >> >>`,
      `<< /Length ${s.length} >>\nstream\n${s}\nendstream`,
    ]),
  ];
  let out = "%PDF-1.4\n";
  const at = objects.map((o, i) => {
    const pos = out.length;
    out += `${i + 1} 0 obj\n${o}\nendobj\n`;
    return pos;
  });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${at.map((p) => `${String(p).padStart(10, "0")} 00000 n \n`).join("")}trailer << /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
  return new TextEncoder().encode(out);
}

/** Two seconds of a falling tone. */
function wav(): Uint8Array<ArrayBuffer> {
  const rate = 8000;
  const n = rate * 2;
  const b = new Uint8Array(44 + n);
  const d = new DataView(b.buffer);
  const text = (o: number, s: string) => [...s].forEach((c, i) => (b[o + i] = c.charCodeAt(0)));
  text(0, "RIFF"); d.setUint32(4, 36 + n, true); text(8, "WAVEfmt "); d.setUint32(16, 16, true); d.setUint16(20, 1, true); d.setUint16(22, 1, true);
  d.setUint32(24, rate, true); d.setUint32(28, rate, true); d.setUint16(32, 1, true); d.setUint16(34, 8, true); text(36, "data"); d.setUint32(40, n, true);
  for (let i = 0; i < n; i++) b[44 + i] = 128 + 40 * Math.sin((2 * Math.PI * i * (900 - i / 40)) / rate);
  return b;
}

export async function fill(dbx: FakeDropbox): Promise<void> {
  const day = 86_400_000;
  const now = Date.now();
  await dbx.put(`${V}/.obsidian/app.json`, "{}", now - 90 * day);
  await dbx.put(`${V}/Walks/2026-04-18 Walk.md`, TOUR, now - 2 * 3600_000);
  await dbx.put(`${V}/Places/Mill pond.md`, POND, now - day);
  await dbx.put(`${V}/Places/East wood.md`, "Old oaks and a stream. Good for owls after sunset.\n", now - 9 * day);
  await dbx.put(`${V}/Equipment.md`, "- [ ] Batteries\n- [ ] Notebook\n- [x] Binoculars\n", now - 3 * day);
  await dbx.put(`${V}/Reading list.md`, "1. *The Peregrine*\n2. *Waterlog*\n3. *The Living Mountain*\n", now - 5 * day);
  await dbx.put(`${V}/Questions for the ranger.md`, "Who closes the north gate in winter?\n", now - 6 * day);
  await dbx.put(`${V}/Season summary.md`, "# Spring\n\nMore warblers than last year, fewer lapwings.\n", now - 12 * day);
  await dbx.put(`${V}/Moon and tides.md`, "High water about an hour later each day.\n", now - 20 * day);
  await dbx.put(`${V}/Attachments/heron.svg`, HERON, now - 30 * day);
  await dbx.put(`${V}/Attachments/survey.pdf`, pdf(), now - 30 * day);
  await dbx.put(`${V}/Attachments/call.wav`, wav(), now - 30 * day);
  await dbx.put(`${V}/Attachments/index.html`, "<script>document.title = 'no'</script>", now - 30 * day);
  await dbx.put("/Obsidian/Recipes/.obsidian/app.json", "{}", now - 80 * day);
  await dbx.put("/Obsidian/Recipes/Bread.md", "500 g flour, 350 g water, 10 g salt.\n", now - 40 * day);
  await dbx.put("/Obsidian/Thesis/.obsidian/app.json", "{}", now - 80 * day);
  await dbx.put("/Obsidian/Thesis/Outline.md", "# Outline\n", now - 50 * day);
  dbx.mkdir("/Photos");
}

export async function demoModel(): Promise<Model> {
  document.documentElement.dataset.demo = DEMO_MARKER;
  const q = new URLSearchParams(location.search);
  const theme = q.get("theme");
  if (theme) document.documentElement.dataset.theme = theme;
  const mode = q.get("demo");
  const name = `demo-${mode || "app"}`;
  // Kept across reloads with `keep`, to check what survives.
  if (!q.has("keep")) await new Promise((r) => { const d = indexedDB.deleteDatabase(name); d.onsuccess = d.onerror = d.onblocked = r; });
  const dbx = new FakeDropbox();
  await fill(dbx);
  (window as unknown as { dbx: FakeDropbox }).dbx = dbx;
  const db = await Db.open(name);
  if (mode === "welcome") return Model.start({ db, fetch: dbx.fetch });
  if (!(await db.get("kv", "login"))) {
    await db.put("kv", { refreshToken: "demo", accessToken: "demo", expiresAt: Date.now() + 1e9, accountId: FAKE_ACCOUNT.account_id, name: FAKE_ACCOUNT.name.display_name, email: FAKE_ACCOUNT.email }, "login");
  }
  const m = await Model.start({ db, fetch: dbx.fetch });
  if (!m.vaults.length && mode !== "empty") await m.addVault({ name: "Field notes", path: V });
  await m.runner.syncNow();
  const v = m.vaults[0]?.id;
  if (mode === "conflict") {
    await m.change(v, "equipment.md", (b) => new TextEncoder().encode(`${new TextDecoder().decode(b)}- [ ] Rain cover (added on the phone)\n`));
    await dbx.put(`${V}/Equipment.md`, "- [x] Batteries\n- [ ] Notebook\n- [x] Binoculars\n- [ ] Thermos (added on the computer)\n");
    await m.runner.syncNow();
  }
  if (mode === "offline") {
    dbx.fault = () => "offline";
    await m.change(v, "equipment.md", (b) => new TextEncoder().encode(`${new TextDecoder().decode(b)}- [ ] Map\n`));
    await m.runner.syncNow();
  }
  // Short addresses for the screenshots: `V` stands for the vault's id.
  if (v && location.hash.startsWith("#/v/V")) history.replaceState(null, "", location.hash.replace("#/v/V", `#/v/${v}`));
  return m;
}
export { FakeDropbox };
