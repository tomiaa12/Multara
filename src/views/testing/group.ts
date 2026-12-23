/** Same screen groups as mobile-agent-testers scripts/dashboard.py: only NN.xml is read. */

const SAME_SCREEN = 0.6;
const SAME_LAYOUT = 0.85;
const OTHER_SCREEN = 0.3;

export type ScreenElement = {
  label: string;
  id: string;
  bounds: number[];
  clickable: boolean;
  selected: boolean;
};

type Shot = {
  key: string;
  nn: string;
  tokens: Set<string>;
  layout: string[];
  start: boolean;
};

type Group = {
  shots: Shot[];
  titles: Map<string, number>;
  start: boolean;
  tabs?: Map<string, number>;
  seen_by?: Record<string, Set<string>>;
  heights?: Map<string, number>;
  texts?: Map<string, number>;
};

export type GroupScreen = {
  tree?: string;
  xml?: string;
  title?: string;
  group?: string;
  elements?: ScreenElement[];
};

export type GroupPersona = {
  key: string;
  screens: Record<string, GroupScreen>;
  _start?: string | null;
};

function bump(map: Map<string, number>, key: string, n = 1) {
  map.set(key, (map.get(key) || 0) + n);
}

function mostCommon(map: Map<string, number>) {
  let best = "";
  let n = 0;
  for (const [key, count] of map) {
    if (count > n) {
      best = key;
      n = count;
    }
  }
  return [best, n] as const;
}

function attr(tag: string, name: string) {
  const match = tag.match(new RegExp(`\\b${name}="([^"]*)"`));
  return match ? match[1] : "";
}

function xmlNodes(xml: string) {
  const nodes: { tag: string; depth: number }[] = [];
  const re = /<node\b([^>]*?)(\/)?>|<\/node>/g;
  let depth = -1;
  let match: RegExpExecArray | null;
  while ((match = re.exec(xml))) {
    if (match[0] === "</node>") {
      depth--;
      continue;
    }
    depth++;
    nodes.push({ tag: match[1] || "", depth });
    if (match[2]) depth--;
  }
  return nodes;
}

export function screenElements(tree: string): ScreenElement[] {
  if (tree.includes("<node")) {
    const out: ScreenElement[] = [];
    for (const { tag } of xmlNodes(tree)) {
      if (attr(tag, "package") === "com.android.systemui") continue;
      const bounds = [...attr(tag, "bounds").matchAll(/-?\d+/g)].map((m) =>
        Number(m[0]),
      );
      const label = (
        attr(tag, "text").trim() || attr(tag, "content-desc").trim()
      ).replace(/\n/g, " ");
      const id = attr(tag, "resource-id").trim();
      if (bounds.length !== 4 || !(label || id)) continue;
      out.push({
        label: label.slice(0, 120),
        id,
        bounds,
        clickable: attr(tag, "clickable") === "true",
        selected: attr(tag, "selected") === "true",
      });
    }
    return out;
  }
  return [
    ...tree.matchAll(
      /^- (?:@e\d+ )?(\w+) "(.*)" centre=\((\d+),(\d+)\)(?: id=(\S+))?(?: (\S+))?/gm,
    ),
  ].map(([, kind, label, x, y, id, state]) => ({
    label,
    id: id || "",
    bounds: [Number(x) - 16, Number(y) - 16, Number(x) + 16, Number(y) + 16],
    clickable: kind === "button" || kind === "field",
    selected: state === "checked",
  }));
}

export function screenLayout(tree: string) {
  if (tree.includes("<node")) {
    return xmlNodes(tree)
      .filter(({ tag }) => attr(tag, "package") !== "com.android.systemui")
      .map(({ tag, depth }) => {
        const kind = attr(tag, "class").split(".").pop() || "";
        const does = ["clickable", "checkable", "scrollable", "password"]
          .filter((key) => attr(tag, key) === "true")
          .map((key) => key[0])
          .join("");
        const named =
          attr(tag, "text").trim() || attr(tag, "content-desc").trim()
            ? "n"
            : "";
        return `${depth}${kind}${does}${named}`;
      });
  }
  return screenElements(tree).map(
    (e) => `0${e.clickable ? "buttonc" : "text"}${e.label ? "n" : ""}`,
  );
}

function findLongestMatch(
  a: string[],
  b: string[],
  alo: number,
  ahi: number,
  blo: number,
  bhi: number,
  bindex: Map<string, number[]>,
) {
  let besti = alo,
    bestj = blo,
    bestsize = 0;
  let j2len = new Map<number, number>();
  for (let i = alo; i < ahi; i++) {
    const newj2len = new Map<number, number>();
    for (const j of bindex.get(a[i]) || []) {
      if (j < blo) continue;
      if (j >= bhi) break;
      const k = (j2len.get(j - 1) || 0) + 1;
      newj2len.set(j, k);
      if (k > bestsize) {
        besti = i - k + 1;
        bestj = j - k + 1;
        bestsize = k;
      }
    }
    j2len = newj2len;
  }
  while (
    besti > alo &&
    bestj > blo &&
    a[besti - 1] === b[bestj - 1]
  ) {
    besti--;
    bestj--;
    bestsize++;
  }
  while (
    besti + bestsize < ahi &&
    bestj + bestsize < bhi &&
    a[besti + bestsize] === b[bestj + bestsize]
  )
    bestsize++;
  return [besti, bestj, bestsize] as const;
}

function matchingSize(a: string[], b: string[]) {
  const bindex = new Map<string, number[]>();
  b.forEach((item, j) => {
    const list = bindex.get(item);
    if (list) list.push(j);
    else bindex.set(item, [j]);
  });
  const queue: [number, number, number, number][] = [[0, a.length, 0, b.length]];
  let matches = 0;
  while (queue.length) {
    const [alo, ahi, blo, bhi] = queue.pop()!;
    const [i, j, k] = findLongestMatch(a, b, alo, ahi, blo, bhi, bindex);
    if (!k) continue;
    matches += k;
    if (alo < i && blo < j) queue.push([alo, i, blo, j]);
    if (i + k < ahi && j + k < bhi) queue.push([i + k, ahi, j + k, bhi]);
  }
  return matches;
}

export function layoutLikeness(a: string[], b: string[]) {
  return a.length && b.length
    ? (2 * matchingSize(a, b)) / (a.length + b.length)
    : 0;
}

export function tokens(elements: ScreenElement[]) {
  const found = new Set<string>();
  for (const e of elements) {
    if (e.id) found.add("id:" + e.id);
    if (
      e.clickable &&
      e.label &&
      e.label.length <= 40 &&
      e.label.replace(/[0123456789 :.,%]/g, "")
    )
      found.add("label:" + e.label);
  }
  return found;
}

function similarity(a: Set<string>, b: Set<string>) {
  const idsA = new Set([...a].filter((t) => t.startsWith("id:")));
  const idsB = new Set([...b].filter((t) => t.startsWith("id:")));
  if (idsA.size >= 3 && idsB.size >= 3) {
    a = idsA;
    b = idsB;
  }
  if (!a.size || !b.size) return 0;
  let shared = 0;
  for (const t of a) if (b.has(t)) shared++;
  return shared / (a.size + b.size - shared);
}

export function titleOf(elements: ScreenElement[]) {
  const texts = elements.filter(
    (e) => e.label && !e.clickable && e.label.length >= 2 && e.label.length <= 40,
  );
  texts.sort((a, b) => a.bounds[1] - b.bounds[1] || a.bounds[0] - b.bounds[0]);
  return texts[0]?.label || "";
}

function sameScreen(a: Shot, b: Shot) {
  const idsA = new Set([...a.tokens].filter((t) => t.startsWith("id:")));
  const idsB = new Set([...b.tokens].filter((t) => t.startsWith("id:")));
  if (idsA.size >= 3 && idsB.size >= 3) {
    const score = similarity(a.tokens, b.tokens);
    return [score, score >= SAME_SCREEN] as const;
  }
  if (a.layout.length >= 3 && b.layout.length >= 3) {
    const score = layoutLikeness(a.layout, b.layout);
    return [score, score >= SAME_LAYOUT] as const;
  }
  const score = similarity(a.tokens, b.tokens);
  return [score, score >= SAME_SCREEN] as const;
}

function toldApart(shot: Shot, group: Group) {
  const mine = new Set([...shot.tokens].filter((t) => t.startsWith("label:")));
  for (const other of group.shots) {
    if (other.key !== shot.key) continue;
    const theirs = new Set(
      [...other.tokens].filter((t) => t.startsWith("label:")),
    );
    if (
      mine.size >= 2 &&
      theirs.size >= 2 &&
      [...mine].filter((t) => theirs.has(t)).length / new Set([...mine, ...theirs]).size <
        OTHER_SCREEN
    )
      return true;
  }
  return false;
}

function steadyTexts(elements: ScreenElement[]) {
  const out: Record<string, number> = {};
  for (const e of elements) {
    const t = e.label;
    if (
      t &&
      !e.clickable &&
      t.length >= 2 &&
      t.length <= 40 &&
      t.replace(/[0123456789 :.,%#+\-/]/g, "") &&
      !(t in out)
    )
      out[t] = e.bounds[1];
  }
  return out;
}

function groupTitle(g: Group) {
  const seenBy = g.seen_by || {};
  const heights = g.heights || new Map<string, number>();
  const texts = g.texts || new Map<string, number>();
  const keys = new Set(g.shots.map((s) => s.key));
  if (Object.keys(seenBy).length && keys.size > 1) {
    const best = Math.max(...Object.values(seenBy).map((v) => v.size));
    if (best >= 2 && best * 2 >= keys.size) {
      return Object.keys(seenBy)
        .filter((t) => seenBy[t].size === best)
        .sort(
          (a, b) =>
            (heights.get(a) || 0) / (texts.get(a) || 1) -
            (heights.get(b) || 0) / (texts.get(b) || 1),
        )[0];
    }
  }
  if (g.tabs && g.shots.length > 1) {
    const [tab, n] = mostCommon(g.tabs);
    if (n * 2 >= g.shots.length) return tab;
  }
  return g.titles.size ? mostCommon(g.titles)[0] : "";
}

export function readScreen(tree: string) {
  const elements = screenElements(tree);
  return {
    elements,
    title: titleOf(elements),
    tokens: tokens(elements),
    layout: screenLayout(tree),
  };
}

export function groupScreens(personas: GroupPersona[]) {
  const groups: Group[] = [];
  for (const p of personas) {
    for (const nn of Object.keys(p.screens).sort()) {
      const screen = p.screens[nn];
      const parsed = readScreen(screen.xml || "");
      if (!screen.elements?.length) screen.elements = parsed.elements;
      if (!screen.title) screen.title = parsed.title;
      const shot: Shot = {
        key: p.key,
        nn,
        tokens: parsed.tokens,
        layout: parsed.layout,
        start: nn === p._start,
      };
      let best: number | null = null;
      let score = 0;
      groups.forEach((g, i) => {
        const [s, enough] = sameScreen(shot, g.shots[0]);
        if (enough && s > score && !toldApart(shot, g)) {
          best = i;
          score = s;
        }
      });
      if (best === null && shot.start)
        best = groups.findIndex((g) => g.start && !toldApart(shot, g));
      if (best === null || best < 0) {
        groups.push({ shots: [], titles: new Map(), start: false });
        best = groups.length - 1;
      }
      const g = groups[best];
      g.shots.push(shot);
      g.start = g.start || shot.start;
      if (screen.title) bump(g.titles, screen.title);
      for (const e of parsed.elements) {
        if (e.selected && e.clickable && e.label) {
          g.tabs ??= new Map();
          bump(g.tabs, e.label.replace(/\s*Tab \d+ of \d+$/, ""));
        }
      }
      for (const [t, y] of Object.entries(steadyTexts(parsed.elements))) {
        g.seen_by ??= {};
        g.heights ??= new Map();
        g.texts ??= new Map();
        (g.seen_by[t] ??= new Set()).add(p.key);
        bump(g.heights, t, y);
        bump(g.texts, t);
      }
      screen.group = `g${best + 1}`;
    }
  }
  return Object.fromEntries(
    groups.map((g, i) => [
      `g${i + 1}`,
      {
        title: groupTitle(g),
        count: g.shots.length,
        members: g.shots.map((s) => s.key + "#" + s.nn),
      },
    ]),
  );
}
