// Capture only the simulator image painted by the panel.
const MAX_BYTES = 18 * 1024 * 1024;
const MAX_MS = 120_000;

export function recordPhoneScreen(
  image: () => HTMLImageElement | null,
  onFinish: (clip: Blob | null) => void,
): () => void {
  const source = image();
  if (!source?.naturalWidth || typeof MediaRecorder === "undefined") throw new Error("No device frame");
  const canvas = document.createElement("canvas");
  const scale = Math.min(1, 1280 / Math.max(source.naturalWidth, source.naturalHeight));
  canvas.width = Math.max(2, Math.round(source.naturalWidth * scale / 2) * 2);
  canvas.height = Math.max(2, Math.round(source.naturalHeight * scale / 2) * 2);
  const context = canvas.getContext("2d");
  if (!context || !canvas.captureStream) throw new Error("Recording unavailable");
  const draw = () => {
    const frame = image();
    if (!frame?.complete || !frame.naturalWidth) return;
    const scale = Math.min(canvas.width / frame.naturalWidth, canvas.height / frame.naturalHeight);
    const width = frame.naturalWidth * scale, height = frame.naturalHeight * scale;
    context.fillStyle = "#000";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(frame, (canvas.width - width) / 2, (canvas.height - height) / 2, width, height);
  };
  draw();
  const stream = canvas.captureStream(12);
  const release = () => stream.getTracks().forEach(track => track.stop());
  let recorder: MediaRecorder;
  try {
    const mimeType = ["video/mp4", "video/webm;codecs=vp8", "video/webm"].find(type => MediaRecorder.isTypeSupported(type));
    recorder = new MediaRecorder(stream, { ...(mimeType ? { mimeType } : {}), videoBitsPerSecond: 900_000 });
    recorder.start(500);
  } catch (error) {
    release();
    throw error;
  }
  const stop = () => { if (recorder.state !== "inactive") recorder.stop(); };
  const timer = setInterval(draw, 84);
  const maximum = setTimeout(stop, MAX_MS);
  const chunks: Blob[] = [];
  let bytes = 0;
  let failed = false;
  recorder.ondataavailable = ({ data }) => {
    if (!data.size) return;
    if (bytes + data.size > MAX_BYTES) { stop(); return; }
    chunks.push(data);
    bytes += data.size;
  };
  recorder.onerror = () => { failed = true; stop(); };
  recorder.onstop = () => {
    clearInterval(timer);
    clearTimeout(maximum);
    release();
    onFinish(!failed && bytes ? new Blob(chunks, { type: recorder.mimeType || chunks[0]!.type }) : null);
  };
  return stop;
}
