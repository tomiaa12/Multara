export const VIEW_LOCATIONS = [
  "workbench.tab",
  "sidebar.item",
  "inbox.rail",
  "task.side",
  "stats.card",
  "settings.section",
  "workflow.nodePanel",
  "editor.custom",
] as const;

export type ViewLocation = (typeof VIEW_LOCATIONS)[number];

export type ExtensionView = {
  extId: string;
  viewId: string;
  title: string;
  location: string;
  remote: boolean;
  url: string;
  entry: string;
  token?: string;
  remotePath?: string;
};
