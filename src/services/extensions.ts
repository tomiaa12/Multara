import { invoke } from "../services/dev-backend";
import type { ExtensionView } from "../extensions/slots";

export type ExtensionRow = {
  name?: string;
  description?: string;
  active?: boolean;
  problems?: { path: string; message: string }[];
  pendingPermissions?: string[];
  runsProcesses?: boolean;
  builtinExample?: boolean;
  row: {
    id: string;
    version: string;
    state: string;
    enabled: boolean;
    sourceUrl?: string;
    pinned?: boolean;
  };
};

export function listExtensions() {
  return invoke<ExtensionRow[]>("list_extensions");
}

export function previewExtension(source: string) {
  return invoke<Record<string, unknown>>("preview_extension", { source });
}

export function commitExtension(stagingId: string) {
  return invoke<ExtensionRow>("commit_extension", { stagingId });
}

export function setExtensionEnabled(id: string, enabled: boolean) {
  return invoke<void>("set_extension_enabled", { id, enabled });
}

export function uninstallExtension(id: string) {
  return invoke<void>("uninstall_extension", { id });
}

export function forkExtension(id: string) {
  return invoke<ExtensionRow>("fork_extension", { id });
}

export function extensionViews(location: string) {
  return invoke<ExtensionView[]>("extension_views", { location });
}

export function restoreExampleExtension() {
  return invoke<ExtensionRow>("restore_example_extension");
}
