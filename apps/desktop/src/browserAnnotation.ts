export type BrowserPoint = { x: number; y: number };

export type BrowserAnnotation = {
  url: string;
  title: string;
  selector?: string;
  html?: string;
  styles?: Record<string, string>;
  region?: { x: number; y: number; width: number; height: number };
  image?: string;
};

export function annotationText(annotation: BrowserAnnotation, note: string) {
  return [
    note.trim(), annotation.title, annotation.url,
    annotation.selector && `Selector: ${annotation.selector}`,
    annotation.region && `Viewport selection: ${JSON.stringify(annotation.region)}`,
    annotation.html && `HTML:\n${annotation.html}`,
    annotation.styles && `Computed CSS:\n${Object.entries(annotation.styles).map(([key, value]) => `${key}: ${value};`).join("\n")}`,
  ].filter(Boolean).join("\n\n");
}

export function annotationFiles(annotation: BrowserAnnotation, note: string): File[] {
  const files = [new File([annotationText(annotation, note)], "browser-context.txt", { type: "text/plain" })];
  if (annotation.image) {
    const image = Uint8Array.from(atob(annotation.image), byte => byte.charCodeAt(0));
    files.push(new File([image], "browser-selection.jpg", { type: "image/jpeg" }));
  }
  return files;
}
