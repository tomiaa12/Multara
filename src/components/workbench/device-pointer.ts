/** 把点击换算到模拟器画面上。图片用 object-fit: contain 铺在盒子里，四周可能留空。 */
export function mapPointerToDevice(input: {
  clientX: number;
  clientY: number;
  left: number;
  top: number;
  boxWidth: number;
  boxHeight: number;
  width: number;
  height: number;
}): { x: number; y: number } | null {
  if (input.width <= 0 || input.height <= 0 || input.boxWidth <= 0 || input.boxHeight <= 0) return null;
  const scale = Math.min(input.boxWidth / input.width, input.boxHeight / input.height);
  const drawnWidth = input.width * scale;
  const drawnHeight = input.height * scale;
  const originX = input.left + (input.boxWidth - drawnWidth) / 2;
  const originY = input.top + (input.boxHeight - drawnHeight) / 2;
  const x = Math.round((input.clientX - originX) / scale);
  const y = Math.round((input.clientY - originY) / scale);
  if (x < 0 || y < 0 || x >= input.width || y >= input.height) return null;
  return { x, y };
}
