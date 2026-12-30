import assert from "node:assert/strict";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { parseScene, serialiseScene, splitFile, syncHeading } from "../src/utils/script/blocks.ts";
import { listScenes, saveScene, SceneChangedError } from "../src/utils/script/sceneFiles.ts";

const PROJECT = "her-majestys-displeasure";

describe("scene text", () => {
  it("writes every real scene back exactly as it was", async () => {
    const scenes = await listScenes(PROJECT);
    assert.ok(scenes.length > 80, `only ${scenes.length} scenes found`);
    for (const scene of scenes) {
      const text = parseScene(scene.body);
      assert.ok(text.blocks.length > 0, scene.id);
      assert.equal(serialiseScene(text), scene.body, scene.id);
    }
  });

  it("changes only the edited line of a real scene", async () => {
    for (const scene of await listScenes(PROJECT)) {
      const text = parseScene(scene.body);
      const block = text.blocks.find((b) => b.type === "dialogue");
      if (!block) continue;
      block.text = "Something new.";
      const before = scene.body.split("\n");
      const after = serialiseScene(text).split("\n");
      assert.equal(after.length, before.length, scene.id);
      assert.equal(after.filter((line, i) => line !== before[i]).length, 1, scene.id);
    }
  });

  it("reads lines without codes the way the site does", () => {
    const { blocks } = parseScene("INT. ROOM - DAY\n\nHe waits.\n\nJOHN\n(quietly)\nHello.\n\nStill talking.\n\na-He goes.\n\nGone.\n");
    assert.deepEqual(blocks.map((b) => b.type),
      ["scene", "action", "character", "parenthetical", "dialogue", "dialogue", "action", "action"]);
  });

  it("ends a speech at a blank line in pasted text", () => {
    const { blocks } = parseScene("JOHN\nHello.\n\nHe goes.", { pasted: true });
    assert.deepEqual(blocks.map((b) => b.type), ["character", "dialogue", "action"]);
  });

  it("writes new lines with codes, capitals, brackets and spacing", () => {
    const body = serialiseScene({ tail: "\n", blocks: [
      { type: "scene", text: "int. shed - day" },
      { type: "character", text: "ringo" },
      { type: "parenthetical", text: "flat" },
      { type: "dialogue", text: "I <3 {drums}." },
      { type: "action", text: "" },
      { type: "transition", text: "CUT TO:" },
    ] });
    assert.equal(body, "\ns-INT. SHED - DAY\n\nc-RINGO\np-(flat)\nd-I \\<3 \\{drums}.\n\nt-CUT TO:\n");
    assert.equal(parseScene(body).blocks[3].text, "I <3 {drums}.");
  });

  it("keeps the frontmatter heading in step, unless it was different on purpose", () => {
    const fm = '---\nheading: "INT. SHED - DAY"\nintOrExt: "INT"\ntimeOfDay: "DAY"\n---\n';
    assert.equal(syncHeading(fm, "s-INT. SHED - DAY", "s-EXT. FIELD - NIGHT (1966)"),
      '---\nheading: "EXT. FIELD - NIGHT (1966)"\nintOrExt: "EXT"\ntimeOfDay: "NIGHT"\n---\n');
    assert.equal(syncHeading(fm, "s-INT. BARN - DAY", "s-EXT. FIELD - NIGHT"), fm);
    assert.equal(syncHeading(fm, "s-INT. SHED - DAY", "s-INT. SHED - DAY"), fm);
  });
});

describe("saving", () => {
  const setup = async () => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), "wready-"));
    const file = path.join(root, "src/content/scripts/show/scenes/episode-1/s1-shed.mdx");
    await fs.mkdir(path.dirname(file), { recursive: true });
    await fs.writeFile(file, '---\ntitle: "Shed"\nsceneNumber: 1\nepisode: "show/episode-1"\n---\n\na-One.\n');
    return { root, file, scene: (await listScenes("show", root))[0] };
  };

  it("saves, keeps the day's first version, and refuses a stale save", async () => {
    const { root, file, scene } = await setup();
    assert.equal(scene.id, "show/episode-1/s1-shed");
    const first = await saveScene({ id: scene.id, version: scene.version, body: "\na-Two.\n" }, root);
    await saveScene({ id: scene.id, version: first.version, body: "\na-Three.\n" }, root);
    assert.equal(splitFile(await fs.readFile(file, "utf8")).body, "\na-Three.\n");

    const day = (await fs.readdir(path.join(root, ".backups/scenes")))[0];
    const backup = await fs.readFile(path.join(root, ".backups/scenes", day, `${scene.id}.mdx`), "utf8");
    assert.match(backup, /a-One\./);

    await assert.rejects(saveScene({ id: scene.id, version: scene.version, body: "\na-Old.\n" }, root), SceneChangedError);
    assert.match(await fs.readFile(file, "utf8"), /a-Three\./);
    await fs.rm(root, { recursive: true });
  });

  it("lists scenes without a place after the others", async () => {
    const { root, file } = await setup();
    await fs.writeFile(path.join(path.dirname(file), "../bar.mdx"), '---\ntitle: "Bar"\nunplaced: 1\n---\n\na-One.\n');
    const scenes = await listScenes("show", root);
    assert.deepEqual(scenes.map((s) => [s.title, s.number, s.placed, s.episode]), [["Shed", 1, true, "episode-1"], ["Bar", 1, false, ""]]);
    await fs.rm(root, { recursive: true });
  });

  it("refuses names that lead out of the scenes folder", async () => {
    const { root, scene } = await setup();
    for (const id of ["../projects/show", "show/../../x", "/etc/passwd", "show", ""]) {
      await assert.rejects(saveScene({ id, version: scene.version, body: "x" }, root));
    }
    await fs.rm(root, { recursive: true });
  });
});
