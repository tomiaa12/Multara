import { t } from "../../i18n";

export type ConfirmChoice = "primary" | "secondary" | "cancel";

export type ConfirmDialogCheckbox = {
  label: string;
  /** 默认不勾选。 */
  checked?: boolean;
  /** 勾选后替换主文案，避免和默认说明打架。 */
  messageWhenChecked?: string;
};

export type ConfirmDialogRequest = {
  message: string;
  detail?: string;
  primary?: string;
  /** 主按钮旁边的第二项。取消仍是关掉弹窗。 */
  secondary?: string;
  /** false 时只显示主按钮（如「了解」），不显示取消 */
  cancel?: string | false;
  type?: "warning" | "info";
  danger?: boolean;
  checkbox?: ConfirmDialogCheckbox;
};

export type ConfirmDialogOutcome = {
  confirmed: boolean;
  checked: boolean;
};

type Pending = {
  request: ConfirmDialogRequest;
  resolve: (choice: ConfirmChoice, checked: boolean) => void;
};

let pending: Pending | null = null;
const listeners = new Set<() => void>();

function notify() {
  for (const listener of listeners) listener();
}

export function getConfirmDialogRequest(): ConfirmDialogRequest | null {
  return pending?.request ?? null;
}

export function onConfirmDialogChange(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function openConfirmDialog(
  message: string,
  options: Omit<ConfirmDialogRequest, "message"> = {},
): Promise<{ choice: ConfirmChoice; checked: boolean }> {
  pending?.resolve("cancel", false);
  const danger = options.danger === true;
  const request: ConfirmDialogRequest = {
    message,
    detail: options.detail,
    type: options.type ?? (danger ? "warning" : "info"),
    danger,
    primary: options.primary ?? (danger ? t("common.delete") : t("common.confirm")),
    secondary: options.secondary,
    cancel: options.cancel === false ? false : (options.cancel ?? t("common.cancel")),
    checkbox: options.checkbox
      ? {
          label: options.checkbox.label,
          checked: options.checkbox.checked === true,
          messageWhenChecked: options.checkbox.messageWhenChecked,
        }
      : undefined,
  };
  return new Promise((resolve) => {
    pending = {
      request,
      resolve: (choice, checked) => resolve({ choice, checked }),
    };
    notify();
  });
}

/** 应用内二次确认；替代 window.confirm，避免右键菜单/失焦把原生弹窗点掉。 */
export function confirmDialog(
  message: string,
  options: Omit<ConfirmDialogRequest, "message"> = {},
): Promise<boolean> {
  return openConfirmDialog(message, options).then((result) => result.choice === "primary");
}

/** 带勾选的确认。勾选默认跟 request.checkbox.checked，未传则为 false。 */
export function confirmDialogWithCheckbox(
  message: string,
  options: Omit<ConfirmDialogRequest, "message"> & { checkbox: ConfirmDialogCheckbox },
): Promise<ConfirmDialogOutcome> {
  return openConfirmDialog(message, options).then((result) => ({
    confirmed: result.choice === "primary",
    checked: result.choice === "primary" && result.checked,
  }));
}

/** 两个操作加取消。主按钮、次按钮、关掉，对应 VS Code 模态框的多个选项。 */
export function chooseDialog(
  message: string,
  options: Omit<ConfirmDialogRequest, "message"> = {},
): Promise<ConfirmChoice> {
  return openConfirmDialog(message, options).then((result) => result.choice);
}

export function finishConfirmDialog(choice: ConfirmChoice, checked = false) {
  const current = pending;
  pending = null;
  notify();
  current?.resolve(choice, checked);
}
