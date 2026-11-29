type UaData = { platform?: string; mobile?: boolean; brands?: { brand: string }[] } | undefined;

const OS_RULES: [RegExp, string][] = [
  [/iPad/, "iPad"],
  [/iPhone|iPod/, "iPhone"],
  [/Android/, "Android"],
  [/Windows/, "Windows"],
  [/Mac OS X|Macintosh/, "Mac"],
  [/CrOS/, "ChromeOS"],
  [/Linux/, "Linux"],
];

/** 顺序有意义：Edge / Opera / 国内壳 UA 都含 Chrome 或 Safari */
const BROWSER_RULES: [RegExp, string][] = [
  [/MicroMessenger/, "WeChat"],
  [/DingTalk/, "DingTalk"],
  [/Lark|Feishu/, "Feishu"],
  [/EdgA?\//, "Edge"],
  [/OPR\//, "Opera"],
  [/Firefox|FxiOS/, "Firefox"],
  [/CriOS|Chrome\//, "Chrome"],
  [/Safari\//, "Safari"],
];

const IN_APP_BROWSER = /MicroMessenger|DingTalk|Lark|Feishu/;

function firstMatch(rules: [RegExp, string][], text: string) {
  return rules.find(([pattern]) => pattern.test(text))?.[1] ?? "";
}

/** 从 UA 推断一个人能看懂的默认设备名，例如「iPhone Safari」 */
export function guessDeviceName(ua: string, uaData?: UaData) {
  const platform = uaData?.platform === "macOS" ? "Mac" : uaData?.platform;
  // iPadOS 默认报桌面 Mac UA，用触控点区分
  const iPadAsMac = /Macintosh/.test(ua) && typeof navigator !== "undefined" && navigator.maxTouchPoints > 1;
  const os = (iPadAsMac ? "iPad" : platform) || firstMatch(OS_RULES, ua);
  const browser = firstMatch(BROWSER_RULES, ua);
  return [os, browser].filter(Boolean).join(" ") || "Web";
}

export function isInAppBrowser(ua: string) {
  return IN_APP_BROWSER.test(ua);
}
