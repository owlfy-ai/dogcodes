// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { avcCodec, phoneVideoSupported, startPhoneVideo } from "./phoneVideo";

const channels: { onmessage?: (packet: ArrayBuffer) => void }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => undefined),
  Channel: class { onmessage?: (packet: ArrayBuffer) => void; constructor() { channels.push(this); } },
}));

type Chunk = { type: string; timestamp: number };
const decoders: FakeDecoder[] = [];
class FakeDecoder {
  state = "unconfigured";
  decodeQueueSize = 0;
  configs: VideoDecoderConfig[] = [];
  chunks: Chunk[] = [];
  constructor(readonly init: VideoDecoderInit) { decoders.push(this); }
  configure(config: VideoDecoderConfig) { this.configs.push(config); this.state = "configured"; }
  decode(chunk: Chunk) { this.chunks.push(chunk); }
  close() { this.state = "closed"; }
  static isConfigSupported = vi.fn(async (config: VideoDecoderConfig) => ({ supported: config.codec.startsWith("avc1.42") }));
}

const description = [1, 0x42, 0xc0, 0x32, 0xff, 0xe1, 0, 1, 0x67, 1, 0, 1, 0x68];
const packet = (tag: number, ...payload: number[]) => new Uint8Array([tag, ...payload]).buffer;
const send = async (data: ArrayBuffer) => {
  channels.at(-1)!.onmessage!(data);
  await new Promise(resolve => setTimeout(resolve, 0));
};

beforeEach(() => {
  channels.length = 0;
  decoders.length = 0;
  vi.stubGlobal("VideoDecoder", FakeDecoder);
  vi.stubGlobal("EncodedVideoChunk", class { constructor(init: Chunk) { return init; } });
  vi.mocked(invoke).mockClear();
});
afterEach(() => vi.unstubAllGlobals());

it("names the codec from the description and needs a Tauri view with WebCodecs", () => {
  expect(avcCodec(new Uint8Array(description))).toBe("avc1.42c032");
  expect(phoneVideoSupported()).toBe(false);
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  expect(phoneVideoSupported()).toBe(true);
});

it("configures the decoder, waits for a key frame and paints decoded pictures", async () => {
  const canvas = document.createElement("canvas");
  const draw = vi.fn();
  canvas.getContext = (() => ({ drawImage: draw })) as unknown as typeof canvas.getContext;
  const size = vi.fn();
  const failed = vi.fn();
  const stop = startPhoneVideo({ taskId: "task", device: { platform: "android", id: "emulator-5554" }, canvas: () => canvas, size, failed });
  expect(invoke).toHaveBeenCalledWith("core_phone_video", expect.objectContaining({ taskId: "task", device: { platform: "android", id: "emulator-5554" } }));

  await send(packet(1, ...description));
  const decoder = decoders[0]!;
  expect(decoder.configs[0]).toMatchObject({ codec: "avc1.42c032", optimizeForLatency: true });
  // A delta before the first key frame cannot be decoded.
  await send(packet(3, 9));
  await send(packet(2, 9));
  await send(packet(3, 9));
  expect(decoder.chunks.map(chunk => chunk.type)).toEqual(["key", "delta"]);
  expect(decoder.chunks[1]!.timestamp).toBeGreaterThan(decoder.chunks[0]!.timestamp);

  const close = vi.fn();
  decoder.init.output({ displayWidth: 1080, displayHeight: 2400, close } as unknown as VideoFrame);
  decoder.init.output({ displayWidth: 1080, displayHeight: 2400, close } as unknown as VideoFrame);
  expect([canvas.width, canvas.height]).toEqual([1080, 2400]);
  expect(draw).toHaveBeenCalledTimes(2);
  expect(close).toHaveBeenCalledTimes(2);
  expect(size).toHaveBeenCalledOnce();
  expect(size).toHaveBeenCalledWith(1080, 2400);

  stop();
  expect(decoder.state).toBe("closed");
  expect(failed).not.toHaveBeenCalled();
});

it("restarts a capture that falls behind and gives up after repeated restarts", async () => {
  const failed = vi.fn();
  startPhoneVideo({ taskId: "task", device: { platform: "ios", id: "sim" }, canvas: () => null, size: () => {}, failed });
  for (let round = 0; round <= 3; round++) {
    await send(packet(1, ...description));
    const decoder = decoders.at(-1)!;
    await send(packet(2, 9));
    decoder.decodeQueueSize = 9;
    await send(packet(3, 9));
  }
  expect(channels).toHaveLength(4);
  expect(failed).toHaveBeenCalledWith("The video preview keeps falling behind.");
});

it("reports an unsupported codec or a capture error once", async () => {
  const failed = vi.fn();
  startPhoneVideo({ taskId: "task", device: { platform: "ios", id: "sim" }, canvas: () => null, size: () => {}, failed });
  await send(packet(1, 1, 0x64, 0, 0x28));
  expect(failed).toHaveBeenCalledWith("This view cannot decode avc1.640028.");

  const other = vi.fn();
  startPhoneVideo({ taskId: "task", device: { platform: "android", id: "emulator-5554" }, canvas: () => null, size: () => {}, failed: other });
  await send(new Uint8Array([0, ...new TextEncoder().encode("Screen recording is unavailable on this device.")]).buffer);
  await send(packet(1, ...description));
  expect(other).toHaveBeenCalledOnce();
  expect(other).toHaveBeenCalledWith("Screen recording is unavailable on this device.");
});

it("falls back when a decoder never produces its first picture, and cancels on stop", async () => {
  vi.useFakeTimers();
  try {
    const failed = vi.fn();
    const start = () => startPhoneVideo({
      taskId: "task", device: { platform: "ios", id: "sim" },
      canvas: () => null, size: vi.fn(), failed,
    });
    const stop = start();
    stop();
    const old = channels[0]!;
    start();
    old.onmessage!(packet(0));
    channels[1]!.onmessage!(packet(1, ...description));
    await vi.advanceTimersByTimeAsync(24_999);
    expect(failed).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(failed).toHaveBeenCalledOnce();
    expect(decoders[0]?.state).toBe("closed");
  } finally {
    vi.useRealTimers();
  }
});
