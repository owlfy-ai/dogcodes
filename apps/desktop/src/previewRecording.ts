const MAX_BYTES = 18 * 1024 * 1024;
const LIMIT_MS = 120_000;

/** A preview image that has loaded, or a canvas a video has painted, and its size. */
function picture(source: HTMLImageElement | HTMLCanvasElement | null) {
  if (source instanceof HTMLImageElement) {
    return source.complete && source.naturalWidth ? { source, width: source.naturalWidth, height: source.naturalHeight } : null;
  }
  return source && source.width > 1 ? { source, width: source.width, height: source.height } : null;
}

export function startPreviewRecording(
  currentImage: () => HTMLImageElement | HTMLCanvasElement | null,
  completed: (file: Blob | null) => void,
  maximumDimension = Infinity,
  browserPointer?: () => {x: number; y: number; click: boolean} | undefined,
): () => void {
  const image = picture(currentImage());
  if (!image || typeof MediaRecorder === "undefined") {
    throw new Error("Browser recording is unavailable on this device.");
  }
  const canvas = document.createElement("canvas");
  const size = Math.min(1, maximumDimension / Math.max(image.width, image.height));
  canvas.width = Math.max(2, Math.round(image.width * size));
  canvas.height = Math.max(2, Math.round(image.height * size));
  const context = canvas.getContext("2d");
  if (!context || !canvas.captureStream) throw new Error("Browser recording is unavailable on this device.");
  const fps = browserPointer ? 30 : 10;
  const draw = () => {
    const frame = picture(currentImage());
    if (!frame) return;
    const scale = Math.min(canvas.width / frame.width, canvas.height / frame.height);
    const width = frame.width * scale, height = frame.height * scale;
    if (width < canvas.width || height < canvas.height) {
      context.fillStyle = "#000";
      context.fillRect(0, 0, canvas.width, canvas.height);
    }
    const left = (canvas.width - width) / 2, top = (canvas.height - height) / 2;
    context.drawImage(frame.source, left, top, width, height);
    const pointer = browserPointer?.();
    if (pointer) {
      context.beginPath();
      context.arc(left + pointer.x * width, top + pointer.y * height, pointer.click ? 9 : 5, 0, Math.PI * 2);
      context.fillStyle = "#12946bda";
      context.fill();
      context.strokeStyle = "white";
      context.lineWidth = 2;
      context.stroke();
    }
  };
  draw();
  const stream = canvas.captureStream(fps);
  let recorder: MediaRecorder;
  try {
    const mimeType = ["video/webm;codecs=vp8", "video/mp4", "video/webm"].find(MediaRecorder.isTypeSupported.bind(MediaRecorder));
    recorder = new MediaRecorder(stream, { ...(mimeType ? { mimeType } : {}), videoBitsPerSecond: browserPointer ? 1_500_000 : 900_000 });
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
  const frames = setInterval(draw, 1000 / fps);
  const timeout = setTimeout(stop, LIMIT_MS);
  recorder.ondataavailable = ({ data }) => {
    if (data.size && bytes + data.size <= (browserPointer ? 24 * 1024 * 1024 : MAX_BYTES)) {
      bytes += data.size;
      chunks.push(data);
      if (browserPointer && bytes >= 23 * 1024 * 1024) stop();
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
