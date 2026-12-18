import { afterEach, expect, it, vi } from "vitest";
import { bindRuntime, ProjectRuntime } from "./projectRuntime";
import { lanAttachmentPath, readLanAttachment, uploadFiles } from "./lanAttachments";
const api = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: api }));
const project = { id: "p", key: "peer", machine: "Workstation", name: "repo", version: 3 };
afterEach(() => api.mockReset());

it("resumes a chunked LAN upload without sending local paths or duplicating bytes", async () => {
  const file = new File([new Uint8Array(270000).fill(65)], "demo.txt");
  const item = { id: crypto.randomUUID(), name: file.name, file };
  let accepted = 12;
  api.mockImplementation(async (method, { call }) => {
    expect(method).toBe("core_lan_control");
    expect(call).toMatchObject({ type: "transfer", key: "peer", project: "p", version: 3 });
    const { step, file } = call.transfer;
    expect(file.path).toBeUndefined();
    if (step.kind === "chunk") {
      expect(step.offset).toBe(accepted);
      const raw = atob(step.bytes);
      expect(raw.length).toBeLessThanOrEqual(262144);
      expect(raw.startsWith("AAA")).toBe(true);
      accepted += raw.length;
    }
    return { Transfer: { offset: accepted, completed: step.kind === "commit" } };
  });
  const [receipt] = await uploadFiles(project, [item], () => "text/plain");
  expect(receipt.uploadId).toBe(item.id);
  expect(receipt.byteLength).toBe(accepted);
  expect(api.mock.calls.map(([, { call }]) => call.transfer.step.kind)).toEqual(["begin", "chunk", "chunk", "commit"]);
});

it("resolves attachment bytes through the bound peer and never a local path", async () => {
  const runtime = new ProjectRuntime({ key: "peer", project: "p", task: "tsk_42" });
  const path = lanAttachmentPath(runtime.id, "msg", 1);
  const release = bindRuntime(runtime);
  api.mockResolvedValueOnce({ Runtime: { data: { data: "aGVs", eof: false } } })
     .mockResolvedValueOnce({ Runtime: { data: { data: "bG8=", eof: true } } });
  try {
    expect(new TextDecoder().decode(await readLanAttachment(path))).toBe("hello");
    expect(api.mock.calls[1][1].call.operation).toEqual({ kind: "attachment", args: { item: "msg", index: 1, offset: 4 } });
  } finally { release(); }
  await expect(readLanAttachment(path)).rejects.toThrow();
  expect(api).toHaveBeenCalledTimes(2);
});
