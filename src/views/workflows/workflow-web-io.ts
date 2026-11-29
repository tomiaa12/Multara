import * as backend from "../../services/backend";
import { isWebClient } from "../../services/runtime-env";
import { saveFile } from "../../services/save-file";
import { t } from "../../i18n";
import type { Workflow } from "../../domain/workflow";
import type { WorkflowExportFile } from "../../dev/workflow-memory";

const EXPORT_FORMAT = "multara-flow/1";
const EXPORT_FORMAT_PREFIX = "multara-flow/";

/** 网页设备连着主机但拿不到主机路径：导入导出都在浏览器里读写文件内容 */
export function usesBrowserFileIo() {
  return !backend.hasBackend() || isWebClient();
}

function parseExportFile(raw: string): WorkflowExportFile {
  const file = JSON.parse(raw) as Partial<WorkflowExportFile> | null;
  if (!file?.format?.startsWith(EXPORT_FORMAT_PREFIX) || !file.definition) {
    throw new Error(t("workflow.web.importInvalid"));
  }
  return { format: file.format, name: file.name ?? "", description: file.description ?? "", definition: file.definition };
}

/** 选 JSON 文件导入；浏览器预览走内存，网页设备按导出格式新建工作流再写入草稿 */
export async function importWorkflowFromBrowser(): Promise<Workflow | null> {
  const text = await backend.pickWorkflowJsonText();
  if (!text) return null;
  if (!backend.hasBackend()) return backend.importWorkflowText(text);
  const file = parseExportFile(text);
  const created = await backend.createWorkflow({ name: file.name || t("workflow.list.blank"), description: file.description });
  await backend.saveWorkflowDraft(created.id, file.definition, created.draftUpdatedAt);
  return created;
}

/** 导出成与主机 export_workflow 相同格式的文件，由浏览器下载 */
export async function exportWorkflowFromBrowser(workflowId: string, slug: string) {
  if (!backend.hasBackend()) {
    backend.downloadWorkflowExport(workflowId);
    return;
  }
  const detail = await backend.getWorkflow(workflowId);
  const file: WorkflowExportFile = {
    format: EXPORT_FORMAT,
    name: detail?.workflow?.name ?? "",
    description: detail?.workflow?.description ?? "",
    definition: detail?.draft,
  };
  await saveFile(`${slug || "workflow"}.multara-flow.json`, JSON.stringify(file, null, 2), { write: async () => undefined });
}
