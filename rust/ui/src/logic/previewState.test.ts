import { describe, expect, it } from "vitest";
import {
  autoNumberDuplicates,
  computeWorkspaceCounts,
  inspectionToRow,
  matchesUnifiedFilter,
  recheckConflictsForFolders,
  remapRenamedParents,
} from "./previewState";
import type { ScannedFileInspection } from "../types";

function makeInspection(
  overrides: Partial<ScannedFileInspection> & { path: string }
): ScannedFileInspection {
  const name = overrides.path.split(/[\\/]/).pop() ?? overrides.path;
  return {
    folder: "C:\\vid",
    original_name: name,
    fixed_name: name,
    issues: [],
    has_problems: false,
    has_cjk: false,
    detected_scripts: [],
    original_len: name.length,
    fixed_len: name.length,
    full_path_len: overrides.path.length,
    fixed_full_path_len: overrides.path.length,
    path_still_too_long: false,
    ...overrides,
  };
}

describe("unified previewState", () => {
  it("flags case-insensitive conflicts and resolves when unchecked", () => {
    const rows = [
      {
        ...inspectionToRow(
          makeInspection({
            path: "C:\\vid\\a.mp4",
            fixed_name: "Same Name.mp4",
            has_problems: true,
          })
        ),
      },
      {
        ...inspectionToRow(
          makeInspection({
            path: "C:\\vid\\b.mp4",
            fixed_name: "same name.mp4",
            has_problems: true,
          })
        ),
      },
    ];

    const flagged = recheckConflictsForFolders(rows);
    expect(flagged[0].status).toBe("conflict");
    expect(flagged[1].status).toBe("conflict");

    const uncheckedSecond = recheckConflictsForFolders(
      flagged.map((r, i) => (i === 1 ? { ...r, checked: false } : r))
    );
    expect(uncheckedSecond[0].status).toBe("ready");
  });

  it("numbers duplicate new names _1, _2 in original-name order", () => {
    const rows = [
      inspectionToRow(makeInspection({ path: "C:\\vid\\第10話.mp4", fixed_name: "Title.mp4" })),
      inspectionToRow(makeInspection({ path: "C:\\vid\\Title.mp4" })),
      inspectionToRow(makeInspection({ path: "C:\\vid\\第2話.mp4", fixed_name: "title.mp4" })),
      inspectionToRow(makeInspection({ path: "C:\\vid\\solo.mp4", fixed_name: "Solo.mp4" })),
    ];
    const numbered = autoNumberDuplicates(rows);
    expect(numbered.map((r) => r.newName)).toEqual([
      "Title_2.mp4",
      "Title.mp4",
      "title_1.mp4",
      "Solo.mp4",
    ]);
    expect(autoNumberDuplicates(numbered)).toEqual(numbered);
    expect(recheckConflictsForFolders(numbered).some((r) => r.status === "conflict")).toBe(false);
  });

  it("computes workspace counts and filters accurately", () => {
    const rows = [
      inspectionToRow(
        makeInspection({
          path: "C:\\vid\\clean.mp4",
        })
      ),
      inspectionToRow(
        makeInspection({
          path: "C:\\vid\\bad  name.mp4",
          fixed_name: "bad name.mp4",
          issues: ["Repeated spaces"],
          has_problems: true,
        })
      ),
      inspectionToRow(
        makeInspection({
          path: "C:\\vid\\한국어.mp4",
          fixed_name: "한국어.mp4",
          has_cjk: true,
          detected_scripts: ["Korean"],
        })
      ),
    ];

    const counts = computeWorkspaceCounts(rows);
    expect(counts.total).toBe(3);
    expect(counts.problems).toBe(1);
    expect(counts.fixableChecked).toBe(1);
    expect(counts.cjk).toBe(1);
    expect(counts.cjkChecked).toBe(1);
    expect(counts.readyToApply).toBe(1);

    expect(
      rows.filter((r) => matchesUnifiedFilter(r, "problems", "")).length
    ).toBe(1);
    expect(rows.filter((r) => matchesUnifiedFilter(r, "cjk", "")).length).toBe(
      1
    );
    expect(rows.filter((r) => matchesUnifiedFilter(r, "ready", "")).length).toBe(
      1
    );
  });
});

describe("remapRenamedParents", () => {
  it("moves rows under renamed nested folders, deepest first", () => {
    const row = inspectionToRow(
      makeInspection({ path: "C:\\vid\\作品\\巻\\Video.mp4" })
    );
    const [out] = remapRenamedParents(
      [row],
      [
        { old_path: "C:\\vid\\作品\\巻", new_path: "C:\\vid\\作品\\Volume" },
        { old_path: "C:\\vid\\作品", new_path: "C:\\vid\\Work" },
      ]
    );
    expect(out.path).toBe("C:\\vid\\Work\\Volume\\Video.mp4");
    expect(out.folder).toBe("C:\\vid\\Work\\Volume");
  });

  it("does not touch sibling folders sharing a name prefix", () => {
    const row = inspectionToRow(makeInspection({ path: "C:\\vid\\作品2\\a.mp4" }));
    const [out] = remapRenamedParents([row], [
      { old_path: "C:\\vid\\作品", new_path: "C:\\vid\\Work" },
    ]);
    expect(out).toBe(row);
  });
});
