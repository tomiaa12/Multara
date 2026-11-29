/** 紧凑级别应用栏的页面主操作挂载点；只在紧凑级别渲染，页面侧 Teleport 需同样按级别启用 */
export const SHELL_APPBAR_ACTIONS_ID = "shell-appbar-actions";

/** 紧凑级别底部标签（按显示顺序），值为导航项 id；其余入口进「更多」抽屉 */
export const SHELL_TAB_IDS: readonly string[] = ["/projects", "/tasks", "/inbox"];

/** 展开级别标题栏面包屑只保留最后几级 */
export const EXPANDED_CRUMB_LIMIT = 2;
/** 中等级别标题栏只显示当前页 */
export const MEDIUM_CRUMB_LIMIT = 1;
