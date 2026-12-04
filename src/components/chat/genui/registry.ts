import { defineAsyncComponent, defineComponent, h, type Component } from "vue";
import { parseQuestions, type ChatQuestion } from "../question-block";
import {
  validateAccordion,
  validateCallout,
  validateCard,
  validateCarousel,
  validateChart,
  validateChecklist,
  validateCode,
  validateColumns,
  validateDiagram,
  validateDiff,
  validateForm,
  validateGallery,
  validateImage,
  validateLink,
  validateLinks,
  validateMap,
  validateMedia,
  validateProgress,
  validateQuote,
  validateStats,
  validateSteps,
  validateTable,
  validateTabs,
  type CardProps,
  type ChartProps,
  type FormProps,
  type StatsProps,
  type TableProps,
  type ValidateResult,
} from "./schema";
import { cardToText, chartToText, formToText, statsToText, tableToText } from "./to-text";
import { t } from "../../../i18n";

export interface GenUiEntry {
  /** 显示名的文案键：块没写标题时，提交消息的第一行用它 */
  label: string;
  validate: (props: unknown) => ValidateResult<unknown>;
  /** null：不在正文里渲染（question 走输入框上方的提问卡片） */
  component: Component | null;
  /** 有提交 / 按钮操作，提交后变只读 */
  interactive: boolean;
  /** 校验通过后的 props 转成纯文字（只认文字的地方用） */
  toText: (props: unknown) => string;
}

/** 校验并转文字；类型不认识或校验失败返回 null */
export function genUiToText(type: string, rawProps: unknown): string | null {
  const entry = registry.get(type);
  const result = entry?.validate(rawProps);
  return entry && result?.ok ? entry.toText(result.props) : null;
}

const registry = new Map<string, GenUiEntry>();

export function registerGenUi(type: string, entry: GenUiEntry) {
  registry.set(type, entry);
}

export function genUiEntry(type: string): GenUiEntry | undefined {
  return registry.get(type);
}

/** 类型的显示名（「表格」「表单」）；不认识的类型原样返回 */
export function genUiLabel(type: string): string {
  const entry = registry.get(type);
  return entry ? t(entry.label) : type;
}

registerGenUi("card", {
  label: "genui.type.card",
  validate: validateCard,
  component: defineAsyncComponent(() => import("./components/GenUiCard.vue")),
  interactive: true,
  toText: (props) => cardToText(props as CardProps),
});
registerGenUi("stats", {
  label: "genui.type.stats",
  validate: validateStats,
  component: defineAsyncComponent(() => import("./components/GenUiStats.vue")),
  interactive: false,
  toText: (props) => statsToText(props as StatsProps),
});
registerGenUi("table", {
  label: "genui.type.table",
  validate: validateTable,
  component: defineAsyncComponent(() => import("./components/GenUiTable.vue")),
  interactive: false,
  toText: (props) => tableToText(props as TableProps),
});
// 图表代码只在出现 chart 块时加载
registerGenUi("chart", {
  label: "genui.type.chart",
  validate: validateChart,
  component: defineAsyncComponent(() => import("./components/GenUiChart.vue")),
  interactive: false,
  toText: (props) => chartToText(props as ChartProps),
});
registerGenUi("form", {
  label: "genui.type.form",
  validate: validateForm,
  component: defineAsyncComponent(() => import("./components/GenUiForm.vue")),
  interactive: true,
  toText: (props) => formToText(props as FormProps),
});
// multara-questions 的别名：props 与提问块的 JSON 相同
function viewComponent(view: string): Component {
  return defineAsyncComponent(async () => {
    const mod = await import("./components/GenUiView.vue");
    return defineComponent({
      name: `GenUi${view}`,
      inheritAttrs: false,
      props: ["data"],
      setup(props) {
        return () => h(mod.default, { view, data: props.data as Record<string, unknown> });
      },
    });
  });
}

function linesOf(items: { title?: string; label?: string; name?: string; text?: string; body?: string; detail?: string }[]) {
  return items.map((item) => item.title || item.label || item.name || item.text || item.body || item.detail || "").filter(Boolean).join("\n");
}

function registerView(
  type: string,
  validate: GenUiEntry["validate"],
  toText: (props: unknown) => string,
) {
  registerGenUi(type, {
    label: `genui.type.${type}`,
    validate,
    component: viewComponent(type),
    interactive: false,
    toText,
  });
}

registerView("steps", validateSteps, (props) => linesOf((props as { items: { title: string; detail: string }[] }).items.map((item) => ({ title: `${item.title}${item.detail ? `: ${item.detail}` : ""}` }))));
registerView("callout", validateCallout, (props) => (props as { body: string }).body);
registerView("checklist", validateChecklist, (props) => (props as { items: { label: string; checked: boolean }[] }).items.map((item) => `${item.checked ? "☑" : "☐"} ${item.label}`).join("\n"));
registerView("image", validateImage, (props) => (props as { caption: string; alt: string; src: string }).caption || (props as { alt: string }).alt || (props as { src: string }).src);
registerView("gallery", validateGallery, (props) => (props as { items: { caption: string; alt: string }[] }).items.map((item) => item.caption || item.alt).filter(Boolean).join("\n"));
registerView("media", validateMedia, (props) => (props as { caption: string; src: string }).caption || (props as { src: string }).src);
registerView("quote", validateQuote, (props) => {
  const quote = props as { text: string; source: string };
  return quote.source ? `${quote.text}\n— ${quote.source}` : quote.text;
});
registerView("progress", validateProgress, (props) => {
  const bar = props as { label: string; value: number };
  return `${bar.label} ${Math.round(bar.value)}%`.trim();
});
registerView("accordion", validateAccordion, (props) => (props as { items: { title: string; body: string }[] }).items.map((item) => `${item.title}\n${item.body}`).join("\n"));
registerView("tabs", validateTabs, (props) => (props as { tabs: { label: string; body: string }[] }).tabs.map((item) => `${item.label}\n${item.body}`).join("\n"));
registerView("code", validateCode, (props) => (props as { code: string }).code);
registerView("diff", validateDiff, (props) => {
  const diff = props as { path: string; lines: { kind: string; text: string }[] };
  const body = diff.lines.map((line) => `${line.kind === "add" ? "+" : line.kind === "del" ? "-" : " "} ${line.text}`).join("\n");
  return diff.path ? `${diff.path}\n${body}` : body;
});
registerView("link", validateLink, (props) => (props as { items: { label: string }[] }).items.map((item) => item.label).join("\n"));
registerView("links", validateLinks, (props) => (props as { items: { title: string; url: string }[] }).items.map((item) => `${item.title} ${item.url}`).join("\n"));
registerView("columns", validateColumns, (props) => (props as { columns: { title: string; body: string }[] }).columns.map((item) => `${item.title}\n${item.body}`).join("\n"));
registerView("carousel", validateCarousel, (props) => linesOf((props as { items: { title: string }[] }).items));
registerView("map", validateMap, (props) => (props as { points: { name: string; lat: number; lng: number }[] }).points.map((point) => `${point.name} (${point.lat}, ${point.lng})`).join("\n"));
registerView("mermaid", validateDiagram, (props) => (props as { source: string }).source);
registerView("svg", validateDiagram, (props) => (props as { source: string }).source);

registerGenUi("question", {
  label: "genui.type.question",
  validate: (props) => {
    const questions = parseQuestions(JSON.stringify(props ?? null));
    return questions.length ? { ok: true, props: questions } : { ok: false, error: "no questions" };
  },
  component: null,
  interactive: true,
  toText: (props) => (props as ChatQuestion[])
    .map((question) => [question.question, ...question.options.map((option) => `- ${option.label}`)].join("\n"))
    .join("\n"),
});
