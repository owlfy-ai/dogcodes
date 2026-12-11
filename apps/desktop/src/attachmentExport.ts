import { invoke } from "@tauri-apps/api/core";

/** Asks where to save a file and writes it. Resolves false when the user cancels. */
export function exportAttachment(name: string, bytes: Uint8Array): Promise<boolean> {
  // The bytes travel as the raw request body; a JSON number array costs several characters per byte.
  const encodedName = btoa(Array.from(new TextEncoder().encode(name), byte => String.fromCharCode(byte)).join(""));
  return invoke<boolean>("core_export_attachment", bytes, { headers: { "x-dogcodes-file-name": encodedName } });
}
