/**
 * Image paste: an image on the clipboard, pasted into a sandbox's terminal, is saved as PNG into the sandbox's
 * paste folder and its container path is typed as a bracketed paste. The page gets the image from the DOM
 * `paste` event of the focused terminal (the IDE gives a web view's code no clipboard read).
 */

/** The image of a paste event, when it holds one; an image wins over text. */
export function imageOf(data: DataTransfer | null): File | undefined {
  if (!data) return undefined;
  for (const item of Array.from(data.items)) {
    if (item.kind === "file" && item.type.startsWith("image/")) {
      const file = item.getAsFile();
      if (file) return file;
    }
  }
  return undefined;
}

/** The PNG bytes of an image as base64; other formats are drawn on a canvas and encoded as PNG. */
export async function pngBase64(image: Blob): Promise<string> {
  const png = image.type === "image/png" ? image : await toPng(image);
  const bytes = new Uint8Array(await png.arrayBuffer());
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  return btoa(binary);
}

async function toPng(image: Blob): Promise<Blob> {
  const bitmap = await createImageBitmap(image);
  const canvas = document.createElement("canvas");
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("the image could not be converted"))), "image/png"),
  );
}

/** The file name of the n-th pasted image (without `.png`): the local time, e.g. `20261027-101503-1`. */
export function pasteName(now: Date, n: number): string {
  const pad = (v: number) => String(v).padStart(2, "0");
  return `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}-${n}`;
}

/** What is typed: a bracketed paste when the program asked for it (Claude Code turns it into `[Image #1]`). */
export function typedPath(path: string, bracketed: boolean): string {
  return bracketed ? `\u001b[200~${path}\u001b[201~` : path;
}
