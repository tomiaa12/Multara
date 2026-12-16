/**
 * 编辑器里已有未保存内容时，磁盘算不算被外部改过。
 * 仍等于上次读入的版本：没人动过文件。等于编辑器当前内容：直接采用即可。
 * 两者都对不上，才是外部改动。
 */
export function diskChangedUnderEdits(saved: string, buffer: string, disk: string): boolean {
  return disk !== saved && disk !== buffer;
}
