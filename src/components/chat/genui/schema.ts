// 每种界面块的 props 校验与归一化。宽进严出：未知字段忽略，超上限截断并提示，
// 只有缺了关键字段才判失败（失败的块按代码块降级显示）。
import { isRecord } from "./block";

export interface Truncation {
  shown: number;
  total: number;
}

export type ValidateResult<P> =
  | { ok: true; props: P; truncated?: Truncation }
  | { ok: false; error: string };

export interface CardProps {
  fields: { label: string; value: string }[];
  body: string;
  /** openCanvas：点了打开已注册的 Canvas（不发消息）；Canvas 关闭时按钮隐藏 */
  actions: { id: string; label: string; style: "primary" | "default"; openCanvas?: string }[];
}

export interface StatsProps {
  items: { label: string; value: string; delta: number | null; unit: string }[];
}

export type ColumnFormat = "text" | "number" | "percent" | "date";
export type Cell = string | number | boolean | null;

export interface TableProps {
  columns: { key: string; label: string; align: "left" | "right"; format: ColumnFormat }[];
  rows: Record<string, Cell>[];
}

export interface ChartProps {
  chartType: "line" | "bar" | "pie";
  xKey: string;
  series: { key: string; label: string }[];
  data: Record<string, string | number>[];
  unit: string;
  stacked: boolean;
}

export type FormFieldKind =
  | "text" | "textarea" | "number" | "select" | "multiselect" | "date" | "time" | "slider" | "switch";

export interface FormField {
  name: string;
  label: string;
  kind: FormFieldKind;
  required: boolean;
  default: unknown;
  placeholder: string;
  options: { value: string; label: string }[];
  min: number | null;
  max: number | null;
  step: number | null;
}

export interface FormProps {
  fields: FormField[];
  submitLabel: string;
}

export const LIMITS = {
  cardFields: 40,
  cardActions: 4,
  statsItems: 8,
  tableColumns: 20,
  tableRows: 200,
  chartSeries: 8,
  chartPoints: 500,
  formFields: 40,
  formOptions: 100,
  text: 2000,
} as const;

const FORM_KINDS: FormFieldKind[] = ["text", "textarea", "number", "select", "multiselect", "date", "time", "slider", "switch"];
const FORMATS: ColumnFormat[] = ["text", "number", "percent", "date"];

function str(value: unknown, max: number = LIMITS.text): string {
  if (typeof value === "string") return value.trim().slice(0, max);
  if (typeof value === "number" && Number.isFinite(value)) return String(value);
  if (typeof value === "boolean") return String(value);
  return "";
}

function num(value: unknown): number | null {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && value.trim() && Number.isFinite(Number(value))) return Number(value);
  return null;
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

/** 截到上限，记下原始条数 */
function cap<T>(items: T[], limit: number): { items: T[]; truncated?: Truncation } {
  if (items.length <= limit) return { items };
  return { items: items.slice(0, limit), truncated: { shown: limit, total: items.length } };
}

function mergeTruncation(...parts: (Truncation | undefined)[]): Truncation | undefined {
  // 多处截断时报行 / 点数那一处（最显眼的那个）
  return parts.find(Boolean);
}

export function validateCard(raw: unknown): ValidateResult<CardProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const fields = list(raw.fields)
    .map((item) => isRecord(item) ? { label: str(item.label, 200), value: str(item.value) } : null)
    .filter((item): item is CardProps["fields"][number] => Boolean(item?.label));
  const seen = new Set<string>();
  const actions = list(raw.actions)
    .map((item) => {
      if (!isRecord(item)) return null;
      const openCanvas = str(item.openCanvas, 64);
      const id = str(item.id, 100) || (openCanvas ? `open-canvas-${openCanvas}` : "");
      const label = str(item.label, 100) || id;
      if (!id || seen.has(id)) return null;
      seen.add(id);
      return {
        id,
        label,
        style: item.style === "primary" ? "primary" as const : "default" as const,
        ...(/^[a-z0-9-]{3,64}$/.test(openCanvas) ? { openCanvas } : {}),
      };
    })
    .filter((item): item is CardProps["actions"][number] => item !== null);
  const body = str(raw.body);
  if (!fields.length && !body && !actions.length) return { ok: false, error: "card is empty" };
  const cappedFields = cap(fields, LIMITS.cardFields);
  return {
    ok: true,
    props: { fields: cappedFields.items, body, actions: actions.slice(0, LIMITS.cardActions) },
    ...(cappedFields.truncated ? { truncated: cappedFields.truncated } : {}),
  };
}

export function validateStats(raw: unknown): ValidateResult<StatsProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const items = list(raw.items)
    .map((item) => {
      if (!isRecord(item)) return null;
      const label = str(item.label, 200);
      const value = str(item.value, 100);
      if (!label || !value) return null;
      return { label, value, delta: num(item.delta), unit: str(item.unit, 20) };
    })
    .filter((item): item is StatsProps["items"][number] => item !== null);
  if (!items.length) return { ok: false, error: "stats.items is empty" };
  const capped = cap(items, LIMITS.statsItems);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

function cell(value: unknown): Cell {
  if (value === null || value === undefined) return null;
  if (typeof value === "number") return Number.isFinite(value) ? value : null;
  if (typeof value === "boolean") return value;
  if (typeof value === "string") return value.slice(0, LIMITS.text);
  return JSON.stringify(value).slice(0, LIMITS.text);
}

export function validateTable(raw: unknown): ValidateResult<TableProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const rawRows = list(raw.rows).filter(isRecord);
  let columns: TableProps["columns"] = list(raw.columns)
    .map((item) => {
      if (typeof item === "string") return item.trim() ? { key: item.trim(), label: item.trim() } : null;
      if (!isRecord(item)) return null;
      const key = str(item.key, 100);
      if (!key) return null;
      return {
        key,
        label: str(item.label, 200) || key,
        align: item.align === "right" ? "right" as const : "left" as const,
        format: FORMATS.includes(item.format as ColumnFormat) ? item.format as ColumnFormat : "text" as const,
      };
    })
    .filter((item): item is NonNullable<typeof item> => item !== null)
    .map((item): TableProps["columns"][number] => ({ align: "left", format: "text", ...item }));
  // 没给列定义时用第一行的键
  if (!columns.length && rawRows.length) {
    columns = Object.keys(rawRows[0]).map((key) => ({ key, label: key, align: "left" as const, format: "text" as const }));
  }
  if (!columns.length) return { ok: false, error: "table.columns is empty" };
  const cappedColumns = cap(columns, LIMITS.tableColumns);
  const cappedRows = cap(rawRows, LIMITS.tableRows);
  const rows = cappedRows.items.map((row) =>
    Object.fromEntries(cappedColumns.items.map((column) => [column.key, cell(row[column.key])])),
  );
  const truncated = mergeTruncation(cappedRows.truncated, cappedColumns.truncated);
  return { ok: true, props: { columns: cappedColumns.items, rows }, ...(truncated ? { truncated } : {}) };
}

export function validateChart(raw: unknown): ValidateResult<ChartProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const chartType = raw.chartType === "bar" || raw.chartType === "pie" ? raw.chartType : raw.chartType === "line" ? "line" : null;
  if (!chartType) return { ok: false, error: "chart.chartType must be line / bar / pie" };
  const xKey = str(raw.xKey, 100);
  if (!xKey) return { ok: false, error: "chart.xKey is required" };
  const series = list(raw.series)
    .map((item) => {
      if (typeof item === "string") return item.trim() ? { key: item.trim(), label: item.trim() } : null;
      if (!isRecord(item)) return null;
      const key = str(item.key, 100);
      return key ? { key, label: str(item.label, 200) || key } : null;
    })
    .filter((item): item is ChartProps["series"][number] => item !== null);
  if (!series.length) return { ok: false, error: "chart.series is empty" };
  const cappedSeries = cap(series, LIMITS.chartSeries);
  const keys = cappedSeries.items.map((item) => item.key);
  const data = list(raw.data)
    .filter(isRecord)
    .map((row) => {
      const point: Record<string, string | number> = { [xKey]: str(row[xKey], 200) };
      for (const key of keys) point[key] = num(row[key]) ?? 0;
      return point;
    });
  if (!data.length) return { ok: false, error: "chart.data is empty" };
  const cappedData = cap(data, LIMITS.chartPoints);
  const truncated = mergeTruncation(cappedData.truncated, cappedSeries.truncated);
  return {
    ok: true,
    props: {
      chartType,
      xKey,
      series: chartType === "pie" ? cappedSeries.items.slice(0, 1) : cappedSeries.items,
      data: cappedData.items,
      unit: str(raw.unit, 20),
      stacked: chartType === "bar" && raw.stacked === true,
    },
    ...(truncated ? { truncated } : {}),
  };
}

export function validateForm(raw: unknown): ValidateResult<FormProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const names = new Set<string>();
  const fields = list(raw.fields)
    .map((item): FormField | null => {
      if (!isRecord(item)) return null;
      const name = str(item.name, 100);
      if (!name || names.has(name)) return null;
      names.add(name);
      const kind = FORM_KINDS.includes(item.kind as FormFieldKind) ? item.kind as FormFieldKind : "text";
      const options = list(item.options)
        .map((option) => {
          if (typeof option === "string" || typeof option === "number") {
            const value = String(option).trim();
            return value ? { value, label: value } : null;
          }
          if (!isRecord(option)) return null;
          const value = str(option.value, 200);
          return value ? { value, label: str(option.label, 200) || value } : null;
        })
        .filter((option): option is FormField["options"][number] => option !== null)
        .slice(0, LIMITS.formOptions);
      // 选择类没有选项就退成文本框
      const effectiveKind = (kind === "select" || kind === "multiselect") && !options.length ? "text" : kind;
      return {
        name,
        label: str(item.label, 200) || name,
        kind: effectiveKind,
        required: item.required === true,
        default: item.default ?? null,
        placeholder: str(item.placeholder, 200),
        options,
        min: num(item.min),
        max: num(item.max),
        step: num(item.step),
      };
    })
    .filter((item): item is FormField => item !== null);
  if (!fields.length) return { ok: false, error: "form.fields is empty" };
  const capped = cap(fields, LIMITS.formFields);
  return {
    ok: true,
    props: { fields: capped.items, submitLabel: str(raw.submitLabel, 40) },
    ...(capped.truncated ? { truncated: capped.truncated } : {}),
  };
}

/** 表单字段的初始值：先用 default，再按类型补空值 */
export function initialFormValue(field: FormField): unknown {
  const value = field.default;
  switch (field.kind) {
    case "switch":
      return value === true || value === "true";
    case "number":
    case "slider": {
      const parsed = num(value);
      if (parsed !== null) return parsed;
      return field.kind === "slider" ? field.min ?? 0 : null;
    }
    case "multiselect":
      return Array.isArray(value) ? value.map(String).filter((item) => field.options.some((option) => option.value === item)) : [];
    case "select": {
      const text = value === null || value === undefined ? "" : String(value);
      return field.options.some((option) => option.value === text) ? text : "";
    }
    default:
      return value === null || value === undefined ? "" : String(value);
  }
}

/** 必填字段为空时返回该字段 name */
export function missingRequired(fields: FormField[], values: Record<string, unknown>): string | null {
  for (const field of fields) {
    if (!field.required || field.kind === "switch") continue;
    const value = values[field.name];
    const empty = value === null || value === undefined
      || (typeof value === "string" && !value.trim())
      || (Array.isArray(value) && !value.length);
    if (empty) return field.name;
  }
  return null;
}

export type StepState = "done" | "current" | "pending" | "failed";
export interface StepsProps { items: { title: string; detail: string; state: StepState }[] }
export interface CalloutProps { tone: "info" | "warning" | "success" | "danger"; body: string }
export interface ChecklistProps { items: { label: string; checked: boolean }[] }
export interface ImageProps { src: string; alt: string; caption: string }
export interface GalleryProps { items: { src: string; alt: string; caption: string }[] }
export interface MediaProps { kind: "audio" | "video"; src: string; caption: string }
export interface QuoteProps { text: string; source: string }
export interface ProgressProps { label: string; value: number }
export interface AccordionProps { items: { title: string; body: string }[] }
export interface TabsProps { tabs: { label: string; body: string }[] }
export interface CodeProps { language: string; code: string }
export interface DiffProps { path: string; lines: { kind: "add" | "del" | "ctx"; text: string }[] }
export interface LinksProps { items: { title: string; url: string; description: string }[] }
export type LinkKind = "project" | "task";
export interface LinkProps { items: { kind: LinkKind; id: string; label: string }[] }
export interface ColumnsProps { columns: { title: string; body: string }[] }
export interface CarouselProps { items: { title: string; image: string; meta: string; body: string }[] }
export interface MapProps { points: { name: string; lat: number; lng: number; detail: string }[] }
export interface DiagramProps { source: string }

const STEP_STATES: StepState[] = ["done", "current", "pending", "failed"];
const CALLOUT_TONES = ["info", "warning", "success", "danger"] as const;

function httpUrl(value: unknown): string {
  const text = str(value, 2000);
  if (text.startsWith("data:image/")) return text.slice(0, 500_000);
  try {
    const url = new URL(text);
    if (url.protocol !== "https:" && url.protocol !== "http:") return "";
    return url.toString();
  } catch {
    return "";
  }
}

export function validateSteps(raw: unknown): ValidateResult<StepsProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const items = list(raw.items).flatMap((item) => {
    if (!isRecord(item)) return [];
    const title = str(item.title, 200);
    if (!title) return [];
    const state = STEP_STATES.includes(item.state as StepState) ? item.state as StepState : "pending";
    return [{ title, detail: str(item.detail), state }];
  });
  if (!items.length) return { ok: false, error: "steps.items is empty" };
  const capped = cap(items, 30);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateCallout(raw: unknown): ValidateResult<CalloutProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const body = str(raw.body);
  if (!body) return { ok: false, error: "callout.body is empty" };
  const tone = CALLOUT_TONES.includes(raw.tone as CalloutProps["tone"]) ? raw.tone as CalloutProps["tone"] : "info";
  return { ok: true, props: { tone, body } };
}

export function validateChecklist(raw: unknown): ValidateResult<ChecklistProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const items = list(raw.items).flatMap((item) => {
    if (typeof item === "string") {
      const label = item.trim().slice(0, 500);
      return label ? [{ label, checked: false }] : [];
    }
    if (!isRecord(item)) return [];
    const label = str(item.label, 500);
    return label ? [{ label, checked: item.checked === true }] : [];
  });
  if (!items.length) return { ok: false, error: "checklist.items is empty" };
  const capped = cap(items, 40);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateImage(raw: unknown): ValidateResult<ImageProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const src = httpUrl(raw.src);
  if (!src) return { ok: false, error: "image.src must be an http(s) or data image URL" };
  return { ok: true, props: { src, alt: str(raw.alt, 200), caption: str(raw.caption, 300) } };
}

export function validateGallery(raw: unknown): ValidateResult<GalleryProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const items = list(raw.items).flatMap((item) => {
    if (!isRecord(item)) return [];
    const src = httpUrl(item.src);
    return src ? [{ src, alt: str(item.alt, 200), caption: str(item.caption, 200) }] : [];
  });
  if (!items.length) return { ok: false, error: "gallery.items is empty" };
  const capped = cap(items, 12);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateMedia(raw: unknown): ValidateResult<MediaProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const src = httpUrl(raw.src);
  if (!src.startsWith("http")) return { ok: false, error: "media.src must be an http(s) URL" };
  return { ok: true, props: { kind: raw.kind === "audio" ? "audio" : "video", src, caption: str(raw.caption, 300) } };
}

export function validateQuote(raw: unknown): ValidateResult<QuoteProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const text = str(raw.text);
  if (!text) return { ok: false, error: "quote.text is empty" };
  return { ok: true, props: { text, source: str(raw.source, 200) } };
}

export function validateProgress(raw: unknown): ValidateResult<ProgressProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const value = num(raw.value);
  if (value === null) return { ok: false, error: "progress.value is required" };
  return { ok: true, props: { label: str(raw.label, 200), value: Math.max(0, Math.min(100, value)) } };
}

export function validateAccordion(raw: unknown): ValidateResult<AccordionProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const items = list(raw.items).flatMap((item) => {
    if (!isRecord(item)) return [];
    const title = str(item.title, 200);
    return title ? [{ title, body: str(item.body) }] : [];
  });
  if (!items.length) return { ok: false, error: "accordion.items is empty" };
  const capped = cap(items, 20);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateTabs(raw: unknown): ValidateResult<TabsProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const tabs = list(raw.tabs).flatMap((item) => {
    if (!isRecord(item)) return [];
    const label = str(item.label, 80);
    return label ? [{ label, body: str(item.body) }] : [];
  });
  if (!tabs.length) return { ok: false, error: "tabs.tabs is empty" };
  return { ok: true, props: { tabs: tabs.slice(0, 8) } };
}

export function validateCode(raw: unknown): ValidateResult<CodeProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const code = typeof raw.code === "string" ? raw.code.slice(0, 20_000) : "";
  if (!code.trim()) return { ok: false, error: "code.code is empty" };
  return { ok: true, props: { language: str(raw.language, 40), code } };
}

export function validateDiff(raw: unknown): ValidateResult<DiffProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const lines = list(raw.lines).flatMap((item) => {
    if (!isRecord(item)) return [];
    const kind: DiffProps["lines"][number]["kind"] = item.kind === "add" || item.kind === "del" ? item.kind : "ctx";
    return [{ kind, text: str(item.text, 500) }];
  });
  if (!lines.length) return { ok: false, error: "diff.lines is empty" };
  const capped = cap(lines, 200);
  return { ok: true, props: { path: str(raw.path, 300), lines: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

const LINK_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

function linkKind(value: unknown): LinkKind | null {
  const text = str(value, 20).toLowerCase();
  if (text === "project" || text === "requirement") return "project";
  if (text === "task") return "task";
  return null;
}

function linkItem(item: unknown): LinkProps["items"] {
  if (!isRecord(item)) return [];
  const kind = linkKind(item.kind);
  const id = str(item.id, 80).toLowerCase();
  if (!kind || !LINK_ID.test(id)) return [];
  return [{ kind, id, label: str(item.label, 200) || id }];
}

/** 应用内蓝色链接：一条需求或任务。只有一条时可以不包 items。 */
export function validateLink(raw: unknown): ValidateResult<LinkProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const source = list(raw.items).length ? list(raw.items) : [raw];
  const items = source.flatMap(linkItem);
  if (!items.length) return { ok: false, error: "link.items is empty" };
  const capped = cap(items, 12);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateLinks(raw: unknown): ValidateResult<LinksProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const items = list(raw.items).flatMap((item) => {
    if (!isRecord(item)) return [];
    const url = httpUrl(item.url);
    const title = str(item.title, 200) || url;
    return url ? [{ title, url, description: str(item.description, 300) }] : [];
  });
  if (!items.length) return { ok: false, error: "links.items is empty" };
  const capped = cap(items, 12);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateColumns(raw: unknown): ValidateResult<ColumnsProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const columns = list(raw.columns).flatMap((item) => {
    if (!isRecord(item)) return [];
    const body = str(item.body);
    return body ? [{ title: str(item.title, 80), body }] : [];
  });
  if (columns.length < 2) return { ok: false, error: "columns.columns needs at least 2" };
  return { ok: true, props: { columns: columns.slice(0, 3) } };
}

export function validateCarousel(raw: unknown): ValidateResult<CarouselProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const items = list(raw.items).flatMap((item) => {
    if (!isRecord(item)) return [];
    const title = str(item.title, 120);
    if (!title) return [];
    return [{ title, image: httpUrl(item.image), meta: str(item.meta, 80), body: str(item.body, 300) }];
  });
  if (!items.length) return { ok: false, error: "carousel.items is empty" };
  const capped = cap(items, 8);
  return { ok: true, props: { items: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateMap(raw: unknown): ValidateResult<MapProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const points = list(raw.points).flatMap((item) => {
    if (!isRecord(item)) return [];
    const lat = num(item.lat);
    const lng = num(item.lng);
    const name = str(item.name, 120);
    if (!name || lat === null || lng === null || lat < -90 || lat > 90 || lng < -180 || lng > 180) return [];
    return [{ name, lat, lng, detail: str(item.detail, 200) }];
  });
  if (!points.length) return { ok: false, error: "map.points is empty" };
  const capped = cap(points, 20);
  return { ok: true, props: { points: capped.items }, ...(capped.truncated ? { truncated: capped.truncated } : {}) };
}

export function validateDiagram(raw: unknown): ValidateResult<DiagramProps> {
  if (!isRecord(raw)) return { ok: false, error: "props must be an object" };
  const source = typeof raw.source === "string" ? raw.source.trim().slice(0, 12_000) : "";
  if (!source) return { ok: false, error: "source is empty" };
  return { ok: true, props: { source } };
}
