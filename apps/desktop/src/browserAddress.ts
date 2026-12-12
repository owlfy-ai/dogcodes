/** Where the address bar's text should go: a page, or a web search for it. */
const searchUrl = "https://www.bing.com/search?q=";
const scheme = /^(?:[a-z][a-z\d+.-]*:\/\/|(?:about|data|file):)/i;
// Development hosts are usually served without TLS.
const local = /^(?:localhost|127(?:\.\d{1,3}){3}|0\.0\.0\.0|\[[\da-f:.]+\]|[^/:?#\s]+\.(?:localhost|local|test|internal))(?::\d{1,5})?(?:[/?#]|$)/i;
const ipv4 = /^\d{1,3}(?:\.\d{1,3}){3}(?::\d{1,5})?(?:[/?#]|$)/;
// A dotted host name with a top-level domain, or any host with a port, and no spaces.
const host = /^(?:[a-z\d](?:[a-z\d-]*[a-z\d])?\.)+[a-z][a-z\d-]{1,62}\.?(?::\d{1,5})?(?:[/?#]\S*)?$/i;
const hostWithPort = /^[a-z\d][a-z\d.-]*:\d{1,5}(?:[/?#]\S*)?$/i;

export function addressUrl(input: string): string | null {
  const text = input.trim();
  if (!text) return null;
  if (scheme.test(text)) return /^javascript:/i.test(text) ? null : text;
  if (!/\s/.test(text)) {
    if (local.test(text) || ipv4.test(text) || hostWithPort.test(text)) return `http://${text}`;
    if (host.test(text)) return `https://${text}`;
  }
  return searchUrl + encodeURIComponent(text);
}
