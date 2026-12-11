import type {
  FileRow,
  ScannedFileInspection,
  UnifiedFilter,
} from "../types";

export const WINDOWS_MAX_PATH = 260;

export function getDirname(filePath: string): string {
  const idx = Math.max(filePath.lastIndexOf("\\"), filePath.lastIndexOf("/"));
  return idx >= 0 ? filePath.slice(0, idx) : "";
}

export function getBasename(filePath: string): string {
  const idx = Math.max(filePath.lastIndexOf("\\"), filePath.lastIndexOf("/"));
  return idx >= 0 ? filePath.slice(idx + 1) : filePath;
}

export function getFolderKey(filePath: string): string {
  return getDirname(filePath).toLowerCase();
}

export function computeFullPathLen(folder: string, filename: string): number {
  const sep = folder ? 1 : 0;
  return (
    Array.from(folder).length + sep + Array.from(filename).length
  );
}

/**
 * After a batch that renamed folders, rows inside those folders still point at the
 * old folder path. `renamed` must be in apply order (deepest first) so nested
 * folders compose: A/B/c -> A/B'/c -> A'/B'/c.
 */
export function remapRenamedParents(
  rows: FileRow[],
  renamed: { old_path: string; new_path: string }[]
): FileRow[] {
  if (renamed.length === 0) return rows;
  return rows.map((row) => {
    let path = row.path;
    for (const r of renamed) {
      const prefix = r.old_path.toLowerCase();
      const next = path.charAt(prefix.length);
      if (path.toLowerCase().startsWith(prefix) && (next === "\\" || next === "/")) {
        path = r.new_path + path.slice(prefix.length);
      }
    }
    if (path === row.path) return row;
    const folder = getDirname(path);
    return {
      ...row,
      path,
      folder,
      fullPathLen: computeFullPathLen(folder, row.newName),
    };
  });
}

export function inspectionToRow(item: ScannedFileInspection): FileRow {
  const changed = item.fixed_name !== item.original_name;
  return {
    path: item.path,
    folder: item.folder,
    originalName: item.original_name,
    newName: item.fixed_name,
    scannedFixedName: item.fixed_name,
    isTranslated: false,
    checked: changed || item.has_cjk,
    status: changed ? "ready" : "clean",
    issues: item.issues,
    hasProblems: item.has_problems,
    hasCjk: item.has_cjk,
    detectedScripts: item.detected_scripts,
    fullPathLen: item.fixed_full_path_len,
    pathStillTooLong: item.path_still_too_long,
  };
}

/** Mirrors Rust `split_ext`: only an ASCII-alphanumeric tail counts as an extension. */
function splitExt(name: string): [string, string] {
  const m = /^(\.*.*?)(\.[A-Za-z0-9]*)$/.exec(name);
  return m && m[1].replace(/^\.+/, "") !== "" ? [m[1], m[2]] : [name, ""];
}

const byOriginal = (a: FileRow, b: FileRow) =>
  a.originalName.localeCompare(b.originalName, undefined, {
    numeric: true,
    sensitivity: "base",
  });

/**
 * Per folder, when renamed rows end up with the same name (e.g. after trimming),
 * number them `_1`, `_2`, … in original-name order instead of flagging a conflict.
 */
export function autoNumberDuplicates(rows: FileRow[]): FileRow[] {
  const taken = new Map<string, Set<string>>();
  const takenIn = (fk: string) => {
    let s = taken.get(fk);
    if (!s) taken.set(fk, (s = new Set()));
    return s;
  };
  const groups = new Map<string, { fk: string; idx: number[] }>();

  rows.forEach((r, i) => {
    const fk = getFolderKey(r.path);
    const renaming =
      r.checked &&
      r.newName !== r.originalName &&
      r.status !== "error" &&
      r.status !== "translating" &&
      r.status !== "applied";
    if (!renaming) {
      takenIn(fk).add((r.status === "applied" ? r.newName : r.originalName).toLowerCase());
      return;
    }
    const key = `${fk}\0${r.newName.toLowerCase()}`;
    const g = groups.get(key) ?? { fk, idx: [] };
    g.idx.push(i);
    groups.set(key, g);
  });

  // Unique names keep their spot first, so numbering never steals one.
  for (const [key, g] of groups) {
    const name = rows[g.idx[0]].newName.toLowerCase();
    if (g.idx.length === 1 && !takenIn(g.fk).has(name)) {
      takenIn(g.fk).add(name);
      groups.delete(key);
    }
  }

  const out = rows.slice();
  for (const g of groups.values()) {
    const used = takenIn(g.fk);
    let n = 1;
    for (const i of [...g.idx].sort((a, b) => byOriginal(rows[a], rows[b]))) {
      const [stem, ext] = splitExt(rows[i].newName);
      let candidate = `${stem}_${n}${ext}`;
      while (used.has(candidate.toLowerCase())) candidate = `${stem}_${++n}${ext}`;
      n++;
      used.add(candidate.toLowerCase());
      out[i] = {
        ...rows[i],
        newName: candidate,
        fullPathLen: computeFullPathLen(rows[i].folder, candidate),
      };
    }
  }
  return out;
}

export function recheckConflictsForFolders(
  rows: FileRow[],
  dirtyFolderKeys?: Set<string>
): FileRow[] {
  const counts = new Map<string, Map<string, number>>();

  for (const row of rows) {
    const fk = getFolderKey(row.path);
    if (dirtyFolderKeys && !dirtyFolderKeys.has(fk)) continue;
    if (
      row.status === "error" ||
      row.status === "translating" ||
      row.status === "applied"
    ) {
      continue;
    }
    if (!row.checked && row.newName === row.originalName) {
      // Untouched clean files still occupy their original name in the folder.
    }
    let folderCounts = counts.get(fk);
    if (!folderCounts) {
      folderCounts = new Map<string, number>();
      counts.set(fk, folderCounts);
    }
    const targetName = row.checked ? row.newName : row.originalName;
    const key = targetName.toLowerCase();
    folderCounts.set(key, (folderCounts.get(key) ?? 0) + 1);
  }

  return rows.map((row) => {
    const fk = getFolderKey(row.path);
    if (dirtyFolderKeys && !dirtyFolderKeys.has(fk)) return row;
    if (
      row.status === "error" ||
      row.status === "translating" ||
      row.status === "applied"
    ) {
      return row;
    }

    const folderCounts = counts.get(fk);
    const targetName = row.checked ? row.newName : row.originalName;
    const count = folderCounts?.get(targetName.toLowerCase()) ?? 0;

    if (count > 1 && row.checked && row.newName !== row.originalName) {
      if (row.status !== "conflict") {
        return {
          ...row,
          savedStatusBeforeConflict: row.status,
          status: "conflict",
        };
      }
      return row;
    }

    if (row.status === "conflict") {
      const fallback = row.newName !== row.originalName ? "ready" : "clean";
      const restored =
        row.savedStatusBeforeConflict &&
        row.savedStatusBeforeConflict !== "conflict"
          ? row.savedStatusBeforeConflict
          : fallback;
      return {
        ...row,
        status: restored,
        savedStatusBeforeConflict: undefined,
      };
    }

    return row;
  });
}

export function computeWorkspaceCounts(rows: FileRow[]) {
  let problems = 0;
  let fixableChecked = 0;
  let cjk = 0;
  let cjkChecked = 0;
  let readyToApply = 0;
  let errors = 0;
  let conflicts = 0;

  for (const row of rows) {
    if (row.hasProblems) problems++;
    if (row.hasCjk) cjk++;
    if (row.status === "error") errors++;
    if (row.status === "conflict") conflicts++;

    if (
      row.checked &&
      row.status !== "applied" &&
      row.status !== "error" &&
      row.status !== "conflict"
    ) {
      if (row.scannedFixedName !== row.originalName) {
        fixableChecked++;
      }
      if (row.hasCjk) {
        cjkChecked++;
      }
      if (row.newName !== row.originalName) {
        readyToApply++;
      }
    }
  }

  return {
    total: rows.length,
    problems,
    fixableChecked,
    cjk,
    cjkChecked,
    readyToApply,
    errors,
    conflicts,
    issuesTotal: errors + conflicts,
  };
}

export function matchesUnifiedFilter(
  row: FileRow,
  filter: UnifiedFilter,
  searchText: string
): boolean {
  const q = searchText.trim().toLowerCase();
  if (q) {
    const inOrig = row.originalName.toLowerCase().includes(q);
    const inNew = row.newName.toLowerCase().includes(q);
    const inFolder = row.folder.toLowerCase().includes(q);
    if (!inOrig && !inNew && !inFolder) return false;
  }

  switch (filter) {
    case "all":
      return true;
    case "problems":
      return row.hasProblems;
    case "cjk":
      return row.hasCjk;
    case "ready":
      return (
        row.checked &&
        row.newName !== row.originalName &&
        row.status !== "applied" &&
        row.status !== "error"
      );
    case "errors":
      return row.status === "error" || row.status === "conflict";
  }
}
