import { Channel, invoke } from "@tauri-apps/api/core";
import { ulid } from "ulid";
import type { DeviceRef } from "./phoneUse";

// Packets from `core_phone_video`: a tag byte and its payload (see the backend's `video` module).
const FAILURE = 0;
const DESCRIPTION = 1;
const KEY = 2;
const DELTA = 3;
const FRAME_US = 33_333;
/** Decoding further behind than this restarts the capture, which begins with a key frame. */
const MAX_QUEUE = 8;
/** More restarts than this within the window give up on video for the device. */
const MAX_RESTARTS = 3;
const RESTART_WINDOW_MS = 15_000;

/** WebCodecs in a Tauri view. Without it the panel keeps its JPEG preview. */
export function phoneVideoSupported() {
  return "__TAURI_INTERNALS__" in window && typeof VideoDecoder !== "undefined" && typeof EncodedVideoChunk !== "undefined";
}

const hex = (byte: number) => byte.toString(16).padStart(2, "0");
/** `avc1.PPCCLL` from an `avcC` record's profile, constraints and level. */
export const avcCodec = (description: Uint8Array) =>
  description.length < 4 ? "avc1.42e01e" : `avc1.${hex(description[1]!)}${hex(description[2]!)}${hex(description[3]!)}`;

/**
 * Decode a device's H.264 preview onto a canvas. Calls `failed` once when the stream or
 * decoder cannot continue, so the caller can fall back to still frames.
 */
export function startPhoneVideo({ taskId, device, canvas, size, failed }: {
  taskId: string;
  device: DeviceRef;
  canvas: () => HTMLCanvasElement | null;
  /** The decoded picture size, whenever it changes. */
  size: (width: number, height: number) => void;
  failed: (reason: string) => void;
}): () => void {
  let stopped = false;
  let generation = 0;
  let firstPaint: ReturnType<typeof setTimeout> | undefined;
  let decoder: VideoDecoder | null = null;
  let awaitingKey = true;
  let timestamp = 0;
  let shown = { width: 0, height: 0 };
  let unsubscribe = () => {};
  // Configuration is asynchronous; packets wait for it in arrival order.
  let queue = Promise.resolve();
  const restarts: number[] = [];

  const fail = (reason: string) => {
    if (stopped) return;
    stop();
    failed(reason);
  };

  const closeDecoder = () => {
    try { decoder?.close(); } catch { /* already closed */ }
    decoder = null;
    awaitingKey = true;
  };

  const paint = (frame: VideoFrame) => {
    try {
      const target = canvas();
      const context = target?.getContext("2d");
      if (stopped || !target || !context) return;
      const width = frame.displayWidth, height = frame.displayHeight;
      if (target.width !== width || target.height !== height) {
        target.width = width;
        target.height = height;
      }
      context.drawImage(frame, 0, 0, width, height);
      clearTimeout(firstPaint);
      if (shown.width !== width || shown.height !== height) {
        shown = { width, height };
        size(width, height);
      }
    } catch (reason) {
      fail(String(reason));
    } finally {
      frame.close();
    }
  };

  const restart = () => {
    const now = Date.now();
    while (restarts.length && now - restarts[0]! > RESTART_WINDOW_MS) restarts.shift();
    restarts.push(now);
    if (restarts.length > MAX_RESTARTS) return fail("The video preview keeps falling behind.");
    unsubscribe();
    closeDecoder();
    subscribe();
  };

  const configure = async (description: Uint8Array, source: number) => {
    const config: VideoDecoderConfig = { codec: avcCodec(description), description, optimizeForLatency: true };
    const support = await VideoDecoder.isConfigSupported(config).catch(() => ({ supported: false }));
    if (stopped || source !== generation) return;
    if (!support.supported) return fail(`This view cannot decode ${config.codec}.`);
    if (!decoder || decoder.state === "closed") {
      const current = new VideoDecoder({
        output: frame => { if (decoder === current) paint(frame); else frame.close(); },
        error: () => { if (!stopped && decoder === current) restart(); },
      });
      decoder = current;
    }
    decoder.configure(config);
    awaitingKey = true;
  };

  const decode = (key: boolean, data: Uint8Array) => {
    if (!decoder || decoder.state !== "configured") return;
    if (awaitingKey && !key) return;
    awaitingKey = false;
    if (decoder.decodeQueueSize > MAX_QUEUE) return restart();
    decoder.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp, data }));
    timestamp += FRAME_US;
  };

  const receive = (packet: ArrayBuffer) => {
    const source = generation;
    const bytes = new Uint8Array(packet);
    const tag = bytes[0];
    const payload = bytes.subarray(1);
    if (tag === FAILURE) return fail(new TextDecoder().decode(payload) || "The video preview stopped.");
    queue = queue.then(async () => {
      if (stopped || source !== generation) return;
      try {
        if (tag === DESCRIPTION) await configure(payload, source);
        else if (tag === KEY || tag === DELTA) decode(tag === KEY, payload);
      } catch (reason) {
        fail(String(reason));
      }
    });
  };

  function subscribe() {
    ++generation;
    // A configured decoder can accept packets without ever outputting a frame.
    // Only guard startup. A static Android screen can legitimately go silent.
    clearTimeout(firstPaint);
    firstPaint = setTimeout(() => fail("No decoded video frame."), device.platform === "ios" ? 25_000 : 12_000);
    const subscriptionId = ulid();
    const channel = new Channel<ArrayBuffer>();
    let current = true;
    channel.onmessage = packet => { if (current && !stopped) receive(packet); };
    const started = invoke("core_phone_video", { taskId, device, subscriptionId, onPacket: channel });
    void started.catch(reason => { if (current) fail(String(reason)); });
    unsubscribe = () => {
      current = false;
      void started.then(() => invoke("core_unsubscribe", { subscriptionId })).catch(() => {});
    };
  }

  function stop() {
    if (stopped) return;
    stopped = true;
    clearTimeout(firstPaint);
    unsubscribe();
    closeDecoder();
  }

  subscribe();
  return stop;
}
