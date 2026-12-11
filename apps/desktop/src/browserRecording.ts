const MAX_BYTES = 18 * 1024 * 1024;
const LIMIT_MS = 120_000;

export function startBrowserRecording(
  currentImage: () => HTMLImageElement | null,
  completed: (file: Blob | null) => void,
): () => void {
  const image = currentImage();
  if (!image?.naturalWidth || typeof MediaRecorder === "undefined") {
    throw new Error("Browser recording is unavailable on this device.");
  }
  const canvas = document.createElement("canvas");
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  const context = canvas.getContext("2d");
  if (!context || !canvas.captureStream) throw new Error("Browser recording is unavailable on this device.");
  const draw = () => {
    const frame = currentImage();
    if (frame?.complete && frame.naturalWidth) context.drawImage(frame, 0, 0, canvas.width, canvas.height);
  };
  draw();
  const stream = canvas.captureStream(10);
  let recorder: MediaRecorder;
  try {
    const mimeType = ["video/webm;codecs=vp8", "video/mp4", "video/webm"].find(MediaRecorder.isTypeSupported.bind(MediaRecorder));
    recorder = new MediaRecorder(stream, { ...(mimeType ? { mimeType } : {}), videoBitsPerSecond: 900_000 });
    recorder.start(500);
  } catch (error) {
    stream.getTracks().forEach(track => track.stop());
    throw error;
  }

  const chunks: Blob[] = [];
  let bytes = 0;
  let failed = false;
  const stop = () => {
    if (recorder.state !== "inactive") recorder.stop();
  };
  const frames = setInterval(draw, 100);
  const timeout = setTimeout(stop, LIMIT_MS);
  recorder.ondataavailable = ({ data }) => {
    if (data.size && bytes + data.size <= MAX_BYTES) {
      bytes += data.size;
      chunks.push(data);
    } else if (data.size) {
      stop();
    }
  };
  recorder.onerror = () => {
    failed = true;
    stop();
  };
  recorder.onstop = () => {
    clearTimeout(timeout);
    clearInterval(frames);
    stream.getTracks().forEach(track => track.stop());
    completed(!failed && bytes ? new Blob(chunks, { type: recorder.mimeType || chunks[0]?.type }) : null);
  };
  return stop;
}
