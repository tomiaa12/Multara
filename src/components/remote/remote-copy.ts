import { t } from "../../i18n";
import { copyText } from "../../utils/clipboard";
import { showToast } from "../ui/toast";

/** 复制并提示结果；HTTP 网页设备没有异步剪贴板，copyText 内部会降级，仍失败时才提示。 */
export async function copyWithToast(text: string) {
  try {
    await copyText(text);
    showToast(t("remote.copied"), "success");
  } catch {
    showToast(t("remote.copyFailed"), "error");
  }
}
