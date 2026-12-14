import { deviceHubBase, type HostDevice } from "../../services/backend";
import { isWebClient } from "../../services/runtime-env";

type Hooks = {
  onFrame: (width: number, height: number) => void;
  onMjpeg: (url: string) => void;
  onError: (message: string) => void;
};

const FIRST_FRAME_MS = 15_000;
const IOS_WEBRTC_TRIAL_MS = 8_000;
const NO_VIDEO = "device.noVideo";

type Chunk = { type: "description" | "keyframe" | "delta" | "seed" | "end"; payload: Uint8Array };

const AVCC_TAGS: Record<number, Chunk["type"] | undefined> = {
  1: "description",
  2: "keyframe",
  3: "delta",
  4: "seed",
  7: "end",
};

class AvccDemuxer {
  private buffer = new Uint8Array(64 * 1024);
  private length = 0;

  push(bytes: Uint8Array): Chunk[] {
    if (this.length + bytes.length > this.buffer.length) {
      let capacity = this.buffer.length;
      while (capacity < this.length + bytes.length) capacity *= 2;
      const grown = new Uint8Array(capacity);
      grown.set(this.buffer.subarray(0, this.length));
      this.buffer = grown;
    }
    this.buffer.set(bytes, this.length);
    this.length += bytes.length;
    const chunks: Chunk[] = [];
    let offset = 0;
    while (this.length - offset >= 4) {
      const view = new DataView(this.buffer.buffer, this.buffer.byteOffset + offset, 4);
      const frameLength = view.getUint32(0, false);
      if (this.length - offset - 4 < frameLength) break;
      if (frameLength >= 1) {
        const type = AVCC_TAGS[this.buffer[offset + 4]!];
        if (type) chunks.push({ type, payload: this.buffer.slice(offset + 5, offset + 4 + frameLength) });
      }
      offset += 4 + frameLength;
    }
    if (offset > 0) {
      this.buffer.copyWithin(0, offset, this.length);
      this.length -= offset;
    }
    return chunks;
  }
}

function avcCodecString(bytes: Uint8Array): string {
  if (bytes.length < 4) return "avc1.42E01E";
  const hex = (byte: number) => byte.toString(16).padStart(2, "0");
  return `avc1.${hex(bytes[1]!)}${hex(bytes[2]!)}${hex(bytes[3]!)}`;
}

const SEMU_MAGIC = 0x53454d55;
const SEMU_HEADER_V1 = 16;
const SEMU_HEADER_V2 = 24;

/** serve-emu 的 SEMU 头：v1 为 16 字节，v2 在后面多 8 字节发送时间。头没剥掉时 Annex-B 解不出来。 */
function semuPayload(raw: ArrayBuffer): { data: Uint8Array; isKey: boolean | null } {
  const bytes = new Uint8Array(raw);
  if (bytes.byteLength <= SEMU_HEADER_V1) return { data: bytes, isKey: null };
  const view = new DataView(raw);
  if (view.getUint32(0, false) !== SEMU_MAGIC) return { data: bytes, isKey: null };
  const version = view.getUint8(4);
  const headerByVersion: Record<number, number> = { 1: SEMU_HEADER_V1, 2: SEMU_HEADER_V2 };
  const header = headerByVersion[version] ?? 0;
  if (!header || bytes.byteLength <= header) return { data: bytes, isKey: null };
  return { data: bytes.subarray(header), isKey: (view.getUint8(5) & 1) !== 0 };
}

function scanAccessUnit(buf: Uint8Array): { isKey: boolean; sps: Uint8Array | null } {
  let isKey = false;
  let sps: Uint8Array | null = null;
  let i = 0;
  while (i + 2 < buf.length) {
    if (buf[i] === 0 && buf[i + 1] === 0) {
      let codeLen = 0;
      if (buf[i + 2] === 1) codeLen = 3;
      else if (i + 3 < buf.length && buf[i + 2] === 0 && buf[i + 3] === 1) codeLen = 4;
      if (codeLen) {
        const nalType = buf[i + codeLen]! & 0x1f;
        if (nalType === 7 && !sps) sps = buf.subarray(i + codeLen);
        if (nalType === 5) isKey = true;
        i += codeLen + 1;
        continue;
      }
    }
    i += 1;
  }
  return { isKey, sps };
}

function webCodecs(): boolean {
  return typeof VideoDecoder !== "undefined" && typeof EncodedVideoChunk !== "undefined";
}

function deviceLocalId(id: string): string {
  if (!id.startsWith("ssh:")) return id;
  const slash = id.indexOf("/");
  return slash >= 0 ? id.slice(slash + 1) : id;
}

export function transportId(device: HostDevice): string | null {
  const id = deviceLocalId(device.id);
  if (device.platform === "ios" && id.startsWith("ios:")) return id.slice(4);
  if (id.startsWith("android:")) return id.slice("android:".length);
  if (id.startsWith("avd:")) {
    const detail = device.detail.includes(" · ") ? device.detail.slice(device.detail.lastIndexOf(" · ") + 3) : device.detail;
    return detail.startsWith("emulator-") ? detail : null;
  }
  return null;
}

export function hubStreamAvailable(device: HostDevice): boolean {
  return transportId(device) !== null;
}

let active: { id: string; stop: () => void } | null = null;
let iosInput: WebSocket | null = null;
let androidInput: WebSocket | null = null;

function taggedJson(tag: number, payload: unknown) {
  const json = new TextEncoder().encode(JSON.stringify(payload));
  const bytes = new Uint8Array(1 + json.byteLength);
  bytes[0] = tag;
  bytes.set(json, 1);
  return bytes;
}

/** serve-sim 的控制口。触摸 0x03，按键 0x04，旋转 0x07。 */
export function sendServeSim(tag: number, payload: unknown) {
  if (!iosInput || iosInput.readyState !== WebSocket.OPEN) return false;
  iosInput.send(taggedJson(tag, payload));
  return true;
}

export function sendDeviceTouch(phase: "begin" | "move" | "end", x: number, y: number) {
  if (sendServeSim(0x03, { type: phase, x, y })) return true;
  if (!androidInput || androidInput.readyState !== WebSocket.OPEN) return false;
  const action = phase === "begin" ? "down" : phase === "move" ? "move" : "up";
  androidInput.send(JSON.stringify({ type: "touch", action, x, y }));
  return true;
}

export function sendDeviceButton(button: "home" | "back" | "app_switcher" | "lock") {
  return sendServeSim(0x04, { button });
}

export function stopHubStream() {
  active?.stop();
  active = null;
}

async function hubBase(host?: string) {
  const local = await deviceHubBase(host || null);
  if (isWebClient() && !host) return `${location.origin}/__multara/device-hub`;
  return local.replace(/\/$/, "");
}

export async function startHubStream(
  device: HostDevice,
  canvas: () => HTMLCanvasElement | null,
  hooks: Hooks,
): Promise<boolean> {
  stopHubStream();
  if (!hubStreamAvailable(device) || device.state !== "booted") return false;
  const id = transportId(device);
  if (!id) return false;
  const base = await hubBase(device.host);
  const session = createSession(device.platform, id, base, canvas, hooks);
  active = { id: device.id, stop: session.stop };
  session.start();
  return true;
}

function createSession(
  platform: HostDevice["platform"],
  id: string,
  base: string,
  canvas: () => HTMLCanvasElement | null,
  hooks: Hooks,
) {
  const vendor = platform === "ios" ? "serve-sim" : "serve-emu";
  const device = encodeURIComponent(id);
  const http = (path: string) => `${base}/vendor/${vendor}${path}`;
  let stopped = true;
  let videoGeneration = 0;
  let frameTimer: number | null = null;
  let firstFrame = false;
  let mjpegIfWebRtcStalls = false;
  let peer: RTCPeerConnection | null = null;
  let videoEl: HTMLVideoElement | null = null;
  let decoder: VideoDecoder | null = null;
  let decoderEpoch = 0;
  let configuring = false;
  let awaitingKeyframe = true;
  let timestamp = 0;
  let controller: AbortController | null = null;
  let socket: WebSocket | null = null;

  const paint = (source: CanvasImageSource, width: number, height: number) => {
    const target = canvas();
    const context = target?.getContext("2d");
    if (!target || !context || width <= 0 || height <= 0) return false;
    if (target.width !== width || target.height !== height) {
      target.width = width;
      target.height = height;
    }
    context.drawImage(source, 0, 0, width, height);
    hooks.onFrame(width, height);
    return true;
  };

  const clearFrameTimer = () => {
    if (frameTimer !== null) window.clearTimeout(frameTimer);
    frameTimer = null;
  };

  const fail = (message: string) => {
    if (stopped) return;
    stop();
    hooks.onError(message);
  };

  const frameReceived = () => {
    if (firstFrame) return;
    firstFrame = true;
    clearFrameTimer();
  };

  const connecting = () => {
    firstFrame = false;
    if (frameTimer !== null) return;
    const wait = mjpegIfWebRtcStalls ? IOS_WEBRTC_TRIAL_MS : FIRST_FRAME_MS;
    frameTimer = window.setTimeout(() => {
      frameTimer = null;
      if (stopped || firstFrame) return;
      if (mjpegIfWebRtcStalls) fallBackToMjpeg();
      else fail(NO_VIDEO);
    }, wait);
  };

  const closePeer = () => {
    peer?.close();
    peer = null;
    if (videoEl) {
      videoEl.srcObject = null;
      videoEl.remove();
      videoEl = null;
    }
  };

  const closeDecoder = () => {
    decoderEpoch += 1;
    try { decoder?.close(); } catch { /* already closed */ }
    decoder = null;
    awaitingKeyframe = true;
  };

  const mjpegUrl = () => http(`/helper/${device}/stream.mjpeg`);

  const fallBackToMjpeg = () => {
    mjpegIfWebRtcStalls = false;
    closePeer();
    controller?.abort();
    closeDecoder();
    clearFrameTimer();
    hooks.onMjpeg(mjpegUrl());
  };

  const presentVideo = (video: HTMLVideoElement, alive: () => boolean) => {
    const draw = () => {
      if (!alive()) return;
      if (video.videoWidth > 0 && video.videoHeight > 0) {
        if (paint(video, video.videoWidth, video.videoHeight)) frameReceived();
      }
      video.requestVideoFrameCallback(draw);
    };
    video.requestVideoFrameCallback(draw);
  };

  const readWebRtc = async (iceServers?: RTCIceServer[]) => {
    const feed = ++videoGeneration;
    closePeer();
    const connection = new RTCPeerConnection(iceServers ? { iceServers } : undefined);
    const video = document.createElement("video");
    video.muted = true;
    video.playsInline = true;
    video.style.cssText = "position:fixed;width:1px;height:1px;opacity:0;pointer-events:none";
    document.body.append(video);
    peer = connection;
    videoEl = video;
    const alive = () => !stopped && videoGeneration === feed && peer === connection;
    const sessionId = crypto.randomUUID();
    const transceiver = connection.addTransceiver("video", { direction: "recvonly" });
    const codecs = RTCRtpReceiver.getCapabilities("video")?.codecs ?? [];
    const h264 = codecs.filter((codec) => codec.mimeType.toLowerCase() === "video/h264");
    if (codecs.length > 0 && transceiver.setCodecPreferences) {
      transceiver.setCodecPreferences([...h264, ...codecs.filter((codec) => !h264.includes(codec))]);
    }
    connection.ontrack = (event) => {
      if (!alive()) return;
      video.srcObject = event.streams[0] ?? new MediaStream([event.track]);
      void video.play().catch(() => undefined);
      presentVideo(video, alive);
    };
    connection.onconnectionstatechange = () => {
      if (alive() && connection.connectionState === "failed") {
        window.setTimeout(() => { if (alive()) void readWebRtc(iceServers); }, 1000);
      }
    };
    try {
      await connection.setLocalDescription(await connection.createOffer());
      await new Promise<void>((resolve) => {
        if (connection.iceGatheringState === "complete") return resolve();
        const timer = window.setTimeout(resolve, 2000);
        connection.addEventListener("icegatheringstatechange", () => {
          if (connection.iceGatheringState === "complete") {
            window.clearTimeout(timer);
            resolve();
          }
        });
      });
      if (!alive()) return;
      const offerUrl = platform === "ios"
        ? http(`/helper/${device}/webrtc/offer`)
        : http(`/webrtc/offer?device=${device}`);
      const response = await fetch(offerUrl, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ type: "offer", sdp: connection.localDescription?.sdp, sessionId, codec: "h264" }),
      });
      if (!alive()) return;
      if (!response.ok) {
        if (mjpegIfWebRtcStalls && response.status !== 409) return fallBackToMjpeg();
        window.setTimeout(() => { if (alive()) void readWebRtc(iceServers); }, 1000);
        return;
      }
      const answer = await response.json() as { sdp?: string };
      if (!answer.sdp || !alive()) return;
      await connection.setRemoteDescription({ type: "answer", sdp: answer.sdp });
      connecting();
    } catch {
      if (alive() && mjpegIfWebRtcStalls) fallBackToMjpeg();
    }
  };

  const requestKeyframe = () => {
    if (socket?.readyState !== WebSocket.OPEN) return;
    socket.send(JSON.stringify({ type: "reset-video", ack: false }));
  };

  const decode = (isKey: boolean, data: Uint8Array) => {
    if (!decoder || decoder.state !== "configured") return;
    if (awaitingKeyframe) {
      if (!isKey) return;
      awaitingKeyframe = false;
    }
    try {
      decoder.decode(new EncodedVideoChunk({ type: isKey ? "key" : "delta", timestamp, data }));
      timestamp += 16_667;
    } catch {
      if (platform === "ios") fallBackToMjpeg();
      else {
        closeDecoder();
        requestKeyframe();
      }
    }
  };

  const openDecoder = () => {
    const current = new VideoDecoder({
      output: (frame) => {
        try {
          if (decoder === current && paint(frame, frame.displayWidth, frame.displayHeight)) frameReceived();
        } finally {
          frame.close();
        }
      },
      error: () => {
        if (stopped || decoder !== current) return;
        if (platform === "ios") fallBackToMjpeg();
        else {
          closeDecoder();
          requestKeyframe();
        }
      },
    });
    decoder = current;
  };

  // 安卓 Annex-B 只认编码串。description 要 avcC，塞裸 SPS 时 WebKit 会解码失败。
  const configureCodec = async (codec: string, epoch: number, isCurrent: () => boolean) => {
    const config: VideoDecoderConfig = { codec, optimizeForLatency: true };
    const support = await VideoDecoder.isConfigSupported(config).catch(() => ({ supported: false }));
    if (!isCurrent() || epoch !== decoderEpoch) return false;
    if (!support.supported) {
      fail("device.noWebCodecs");
      return false;
    }
    try {
      if (!decoder || decoder.state === "closed") openDecoder();
      decoder?.configure(config);
      return true;
    } catch {
      fail("device.noWebCodecs");
      return false;
    }
  };

  const configure = async (description: Uint8Array) => {
    const codec = avcCodecString(description);
    const config = { codec, description, optimizeForLatency: true };
    const support = await VideoDecoder.isConfigSupported(config).catch(() => ({ supported: false }));
    if (stopped || !support.supported) return false;
    if (!decoder || decoder.state === "closed") openDecoder();
    decoder?.configure(config);
    awaitingKeyframe = true;
    return true;
  };

  const readAvcc = async () => {
    const feed = ++videoGeneration;
    const videoController = new AbortController();
    controller = videoController;
    const demuxer = new AvccDemuxer();
    const alive = () => !stopped && videoGeneration === feed && controller === videoController;
    connecting();
    try {
      const response = await fetch(http(`/helper/${device}/stream.avcc`), { signal: videoController.signal });
      if (!alive()) return;
      if (response.status === 409) {
        controller = null;
        mjpegIfWebRtcStalls = false;
        void readWebRtc();
        return;
      }
      if (!response.ok || !response.body) throw new Error(String(response.status));
      const reader = response.body.getReader();
      for (;;) {
        const timer = window.setTimeout(() => videoController.abort(), FIRST_FRAME_MS);
        let result: ReadableStreamReadResult<Uint8Array>;
        try {
          result = await reader.read();
        } finally {
          window.clearTimeout(timer);
        }
        if (!alive()) return;
        if (result.done) break;
        for (const chunk of demuxer.push(result.value)) {
          if (chunk.type === "seed") {
            const bitmap = await createImageBitmap(new Blob([Uint8Array.from(chunk.payload)], { type: "image/jpeg" })).catch(() => null);
            if (bitmap && alive()) {
              paint(bitmap, bitmap.width, bitmap.height);
              frameReceived();
              bitmap.close();
            }
          } else if (chunk.type === "description") {
            const configured = await configure(chunk.payload);
            if (!alive()) return;
            if (!configured) {
              await reader.cancel().catch(() => undefined);
              if (alive()) fallBackToMjpeg();
              return;
            }
          } else if (chunk.type === "keyframe" || chunk.type === "delta") {
            decode(chunk.type === "keyframe", chunk.payload);
          }
        }
      }
      if (alive()) {
        window.setTimeout(() => { if (alive()) void readAvcc(); }, 1000);
      }
    } catch {
      if (alive()) window.setTimeout(() => { if (alive()) void readAvcc(); }, 1000);
    }
  };

  const connectSemu = () => {
    const wsBase = base.replace(/^http/, "ws");
    const ws = new WebSocket(`${wsBase}/vendor/serve-emu/ws?device=${device}&frame-meta=1`);
    ws.binaryType = "arraybuffer";
    socket = ws;
    androidInput = ws;
    connecting();
    ws.onmessage = (event) => {
      if (stopped || socket !== ws) return;
      if (typeof event.data === "string") {
        try {
          const message = JSON.parse(event.data) as { type?: string };
          if (message.type === "video-session") {
            configuring = false;
            closeDecoder();
            requestKeyframe();
          }
        } catch { /* 非视频控制消息 */ }
        return;
      }
      if (!(event.data instanceof ArrayBuffer)) return;
      const packet = semuPayload(event.data);
      const needsScan = packet.isKey === null || (packet.isKey && (!decoder || decoder.state !== "configured"));
      const scanned = needsScan ? scanAccessUnit(packet.data) : null;
      const key = packet.isKey ?? scanned?.isKey ?? false;
      if (scanned?.sps && (!decoder || decoder.state !== "configured")) {
        if (configuring) return;
        configuring = true;
        const epoch = decoderEpoch;
        const isCurrent = () => !stopped && socket === ws;
        const codec = avcCodecString(scanned.sps);
        // 连上时服务端已经发过一张带 SPS 的关键帧。配解码器是异步的，配好后直接解这张。
        // 再要一张会被 500ms 冷却合并掉，下一次自然关键帧可能要几分钟，15 秒就会判没画面。
        const accessUnit = packet.data.slice();
        void configureCodec(codec, epoch, isCurrent).then((configured) => {
          if (!isCurrent() || epoch !== decoderEpoch) return;
          configuring = false;
          awaitingKeyframe = true;
          if (configured) decode(true, accessUnit);
        });
        return;
      }
      if (!decoder || decoder.state !== "configured") {
        if (!key && !configuring) requestKeyframe();
        return;
      }
      decode(key, packet.data);
    };
    ws.onclose = () => {
      if (socket !== ws || stopped) return;
      socket = null;
      configuring = false;
      closeDecoder();
      window.setTimeout(() => { if (!stopped) connectSemu(); }, 1000);
    };
  };

  const probe = async () => {
    try {
      const response = await fetch(http(`/api?device=${device}`));
      if (!response.ok) return null;
      const body = await response.json() as { streamSettings?: { transport?: string }; stream?: { transport?: string } };
      return body.streamSettings ?? body.stream ?? null;
    } catch {
      return null;
    }
  };

  const startIosWithoutWebCodecs = async () => {
    if (typeof RTCPeerConnection === "undefined") return fallBackToMjpeg();
    const settings = await probe();
    if (stopped) return;
    mjpegIfWebRtcStalls = settings?.transport !== "webrtc";
    clearFrameTimer();
    connecting();
    void readWebRtc();
  };

  const startAndroid = async () => {
    const settings = await probe();
    if (stopped) return;
    if (settings?.transport === "webrtc") {
      if (typeof RTCPeerConnection === "undefined") return fail("device.noWebRtc");
      mjpegIfWebRtcStalls = false;
      void readWebRtc();
      return;
    }
    if (webCodecs()) connectSemu();
    else fail("device.noWebCodecs");
  };

  const primeIos = () => {
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), 2000);
    void fetch(mjpegUrl(), { signal: controller.signal })
      .then((response) => response.body?.getReader().read())
      .catch(() => undefined)
      .finally(() => {
        window.clearTimeout(timer);
        controller.abort();
      });
  };

  const attach = async () => {
    if (platform !== "ios") return;
    await fetch(http("/grid/api/start"), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ udid: id }),
    }).catch(() => undefined);
  };

  const connectIosInput = () => {
    const wsBase = base.replace(/^http/, "ws");
    const ws = new WebSocket(`${wsBase}/vendor/serve-sim/helper/ws?device=${device}`);
    ws.binaryType = "arraybuffer";
    iosInput = ws;
    ws.onclose = () => {
      if (iosInput !== ws || stopped) return;
      iosInput = null;
      window.setTimeout(() => { if (!stopped) connectIosInput(); }, 1000);
    };
  };

  const start = () => {
    if (!stopped) return;
    stopped = false;
    connecting();
    if (platform === "ios") {
      connectIosInput();
      primeIos();
      void attach().then(() => {
        if (stopped) return;
        if (webCodecs()) void readAvcc();
        else void startIosWithoutWebCodecs();
      });
      return;
    }
    void startAndroid();
  };

  const stop = () => {
    if (stopped) return;
    stopped = true;
    videoGeneration += 1;
    clearFrameTimer();
    controller?.abort();
    closePeer();
    closeDecoder();
    if (androidInput === socket) androidInput = null;
    socket?.close();
    socket = null;
    if (iosInput) {
      const socket = iosInput;
      iosInput = null;
      socket.close();
    }
  };

  return { start, stop };
}
