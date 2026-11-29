/** 按顺序匹配，靠前的优先：Edge / Opera / 三星浏览器的 UA 里也带 Chrome，Chrome 的 UA 里也带 Safari。 */
const BROWSERS: [RegExp, string][] = [
  [/Edg(?:e|A|iOS)?\//, "Edge"],
  [/OPR\/|Opera/, "Opera"],
  [/SamsungBrowser\//, "Samsung Internet"],
  [/Firefox\/|FxiOS\//, "Firefox"],
  [/Chrome\/|CriOS\//, "Chrome"],
  [/Safari\//, "Safari"],
];

/** iPhone / iPad 的 UA 里也带 Mac OS X，所以放在 Mac 前面。 */
const PLATFORMS: [RegExp, string][] = [
  [/iPhone/, "iPhone"],
  [/iPad/, "iPad"],
  [/Android/, "Android"],
  [/Windows/, "Windows"],
  [/Macintosh|Mac OS X/, "Mac"],
  [/CrOS/, "ChromeOS"],
  [/Linux/, "Linux"],
];

function firstMatch(table: [RegExp, string][], userAgent: string) {
  return table.find(([pattern]) => pattern.test(userAgent))?.[1];
}

/** 从 User-Agent 取「平台 浏览器」简称，如「iPhone Safari」；认不出来返回空串。 */
export function browserLabel(userAgent?: string | null): string {
  const text = userAgent ?? "";
  return [firstMatch(PLATFORMS, text), firstMatch(BROWSERS, text)].filter(Boolean).join(" ");
}
