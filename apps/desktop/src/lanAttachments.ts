import type { AttachmentUploadRequest } from "@dogcodes/protocol";
import type { Attachment } from "./attachments";
import { translate as t } from "./i18n";
import { lanCall } from "./lanApi";
import type { LanProject } from "./LanProjects";
import { runtimeFor } from "./projectRuntime";

export type UploadStep = { kind: "begin" | "commit" | "abort" } | { kind: "chunk"; offset: number; bytes: string };
const limit = 25 * 1024 * 1024;
export async function uploadFiles(project: LanProject, items: Attachment[], mime: (file: File) => string) {
  if (items.length > 16 || items.reduce((total, item) => total + (item.file?.size ?? 0), 0) > limit) throw new Error(t("attachments.limit"));
  const files: AttachmentUploadRequest[] = [];
  for (const item of items) {
    if (!item.file) throw new Error(t("attachments.unreadable"));
    const bytes = new Uint8Array(await item.file.arrayBuffer());
    const digest = await crypto.subtle.digest("SHA-256", bytes);
    const file = { uploadId: item.id, name: item.name, mimeType: mime(item.file), byteLength: bytes.length,
      sha256: Array.from(new Uint8Array(digest), n => n.toString(16).padStart(2, "0")).join("") };
    const send = async (step: UploadStep) => (await lanCall<{ Transfer: { offset: number; completed: boolean } }>({
      type: "transfer", key: project.key, project: project.id, version: project.version, transfer: { file, step },
    })).Transfer;
    const start = await send({ kind: "begin" });
    let offset = start.offset;
    try {
      if (!Number.isSafeInteger(offset) || offset < 0 || offset > bytes.length) throw new Error(t("uploads.receiptMismatch"));
      while (offset < bytes.length) {
        const chunk = bytes.subarray(offset, offset + 256 * 1024);
        let raw = "";
        for (let n = 0; n < chunk.length; n += 8192) raw += String.fromCharCode(...chunk.subarray(n, n + 8192));
        const response = await send({ kind: "chunk", offset, bytes: btoa(raw) });
        offset += chunk.length;
        if (response.offset !== offset) throw new Error(t("uploads.receiptMismatch"));
      }
      if (!start.completed && !(await send({ kind: "commit" })).completed) throw new Error(t("uploads.receiptMismatch"));
      files.push(file);
    } catch (error) {
      if (String(error) !== "Network") await send({ kind: "abort" }).catch(() => {});
      throw error;
    }
  }
  return files;
}

export function lanAttachmentPath(taskId: string, item: string, index: number) {
  return "lan-attachment:" + JSON.stringify([taskId, item, index]);
}

export async function readLanAttachment(path: string) {
  const [task, item, index] = JSON.parse(path.slice("lan-attachment:".length));
  const runtime = runtimeFor(task);
  if (!runtime) throw new Error(t("app.taskMissing"));
  let encoded = "";
  for (;;) {
    const { data, eof } = await runtime.call<{ data: string; eof: boolean }>("attachment", { item, index, offset: encoded.length });
    if ((!data && !eof) || encoded.length + data.length > Math.ceil(limit / 3) * 4) throw new Error(t("attachments.unreadable"));
    encoded += data;
    if (eof) return Uint8Array.from(atob(encoded), c => c.charCodeAt(0));
  }
}
