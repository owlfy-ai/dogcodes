import { expect, it } from "vitest";
import { addressUrl } from "./browserAddress";

it("opens addresses as typed, preferring HTTPS for public sites", () => {
  expect(addressUrl("  https://example.com/a?b=1 ")).toBe("https://example.com/a?b=1");
  expect(addressUrl("example.com")).toBe("https://example.com");
  expect(addressUrl("docs.example.co.uk/path#top")).toBe("https://docs.example.co.uk/path#top");
  expect(addressUrl("about:blank")).toBe("about:blank");
});

it("uses HTTP for development hosts", () => {
  expect(addressUrl("localhost:3000")).toBe("http://localhost:3000");
  expect(addressUrl("localhost")).toBe("http://localhost");
  expect(addressUrl("127.0.0.1:8080/api")).toBe("http://127.0.0.1:8080/api");
  expect(addressUrl("[::1]:5173")).toBe("http://[::1]:5173");
  expect(addressUrl("app.test")).toBe("http://app.test");
  expect(addressUrl("devbox:8080")).toBe("http://devbox:8080");
  expect(addressUrl("192.168.1.20")).toBe("http://192.168.1.20");
});

it("searches for anything that is not an address", () => {
  expect(addressUrl("react hooks")).toBe("https://www.bing.com/search?q=react%20hooks");
  expect(addressUrl("useEffect")).toBe("https://www.bing.com/search?q=useEffect");
  expect(addressUrl("如何 配置 vite")).toBe(`https://www.bing.com/search?q=${encodeURIComponent("如何 配置 vite")}`);
  expect(addressUrl("javascript:alert(1)")).toMatch(/^https:\/\/www\.bing\.com\/search\?q=/);
  expect(addressUrl("   ")).toBeNull();
});
