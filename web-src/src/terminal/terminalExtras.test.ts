import { describe, expect, it } from "vitest";
import { LIMIT, osc52 } from "./osc52";
import { PathScanner, resolvePath } from "./pathLinks";
import { isWebUrl, MAX_URL_LENGTH, scanUrls } from "./urlLinks";

const COLUMNS = 60;

function edgeLine(text: string): string {
  return " ".repeat(COLUMNS - text.length) + text;
}

function tableRow(number: string, date: string, commit: string, path: string): string {
  const pad = (s: string, n: number) => s.padEnd(n);
  return `  │ ${pad(number, 3)} │ ${pad(date, 7)} │ ${pad(commit, 8)} │ ${pad(path, 25)} │`;
}

function paths(scanner: PathScanner, line: string) {
  return scanner.scan(line).map((c) => [line.slice(c.start, c.end), c.path, c.joined, c.line, c.column]);
}

describe("OSC 52", () => {
  const b64 = (text: string) => btoa(String.fromCharCode(...new TextEncoder().encode(text)));

  it("copies valid UTF-8 text whatever the target", () => {
    expect(osc52(`c;${b64("žluťoučký kůň")}`)).toEqual({ kind: "copy", text: "žluťoučký kůň" });
    expect(osc52(`;${b64("x")}`)).toEqual({ kind: "copy", text: "x" });
    expect(osc52(`p;${b64("wrapped text").replace(/(.{4})/g, "$1\n")}`)).toEqual({ kind: "copy", text: "wrapped text" });
  });

  it("ignores queries, empty and invalid payloads, and drops oversized ones", () => {
    expect(osc52("c;?")).toEqual({ kind: "ignore" });
    expect(osc52("c;")).toEqual({ kind: "ignore" });
    expect(osc52("c;not base64!")).toEqual({ kind: "ignore" });
    expect(osc52("c;/w==")).toEqual({ kind: "ignore" });
    expect(osc52("nodata")).toEqual({ kind: "ignore" });
    expect(osc52(`c;${"A".repeat(LIMIT + 4)}`)).toEqual({ kind: "tooLarge" });
  });
});

describe("path links", () => {
  it("finds paths with line and column, not URLs, home paths or numbers", () => {
    const scanner = new PathScanner(() => COLUMNS);
    expect(paths(scanner, "Edited src/main/Shop.java:12:5 and done.")).toEqual([
      ["src/main/Shop.java:12:5", "src/main/Shop.java", false, 12, 5],
    ]);
    expect(paths(scanner, "Compare /opt/lib/Cart.java:3 with ./README.md.").map((p) => p[0])).toEqual([
      "/opt/lib/Cart.java:3",
      "./README.md",
    ]);
    expect(paths(scanner, "See src/čeština/Šablona.java:3")[0][1]).toBe("src/čeština/Šablona.java");
    expect(paths(scanner, "~/opt/lib/Tax.java $HOME/opt/x.java")).toEqual([]);
    expect(paths(scanner, "Hole 2.6.0 started at 12:30").map((p) => p[1])).toEqual([]);
    expect(paths(scanner, "Open https://example.com/src/main/Shop.java").every((p) => p[1] !== "/src/main/Shop.java")).toBe(true);
  });

  it("joins a path the agent wrapped at the right edge", () => {
    const scanner = new PathScanner(() => COLUMNS);
    scanner.scan(edgeLine("  - src/main/PublishedCampaignSer"));
    // the token keeps its own candidate: the joined one is linked only when it is a file
    expect(paths(scanner, "    vice.java:3 (published)")).toEqual([
      ["vice.java:3", "src/main/PublishedCampaignService.java", true, 3, undefined],
      ["vice.java:3", "vice.java", false, 3, undefined],
    ]);
  });

  it("keeps a line's first path and the fragment when the line in between starts with a word", () => {
    const scanner = new PathScanner(() => 40);
    scanner.scan("changed crates/hole-core/src/paths.rs");
    expect(paths(scanner, "README.md was also changed").map((p) => p[1])).toContain("README.md");
    expect(scanner.scan("  vice.java").some((c) => c.joined)).toBe(true);
  });

  it("tells the edge by the screen column, not the string index, after wide characters", () => {
    const line = "✅✅ src/main/Shop";
    // each ✅ takes two cells: the path ends at the right edge of 20 columns, though the string is 17 long
    const column = (i: number) => (i < 2 ? 2 * i : i + 2) + 1;
    const scanner = new PathScanner(() => 20);
    scanner.scan(line, column);
    expect(scanner.scan("  .java").find((c) => c.joined)?.path).toBe("src/main/Shop.java");
  });

  it("joins a path wrapped over three lines and after a slash", () => {
    const three = new PathScanner(() => COLUMNS);
    three.scan(edgeLine("  - src/main/camp"));
    three.scan(edgeLine("    aign/service/Publish"));
    const last = three.scan("    edCampaignService.java");
    expect(last.find((c) => c.joined)?.path).toBe("src/main/campaign/service/PublishedCampaignService.java");

    const slash = new PathScanner(() => COLUMNS);
    slash.scan(edgeLine("  - src/main/campaign/"));
    expect(slash.scan("    PublishedCampaignService.java").find((c) => c.joined)?.path).toBe(
      "src/main/campaign/PublishedCampaignService.java",
    );
  });

  it("does not join a line ending before the edge, and fragments expire", () => {
    const short = new PathScanner(() => COLUMNS);
    short.scan("  - src/main/PublishedCampaignSer");
    expect(short.scan("    vice.java").some((c) => c.joined)).toBe(false);

    const old = new PathScanner(() => COLUMNS);
    old.scan(edgeLine("  - src/main/PublishedCampaignSer"));
    old.scan("unrelated");
    old.scan("unrelated");
    old.scan("unrelated");
    expect(old.scan("    vice.java").some((c) => c.joined)).toBe(false);

    const tree = new PathScanner(() => COLUMNS);
    tree.scan(edgeLine("├── src/main/PublishedCampaignSer"));
    expect(tree.scan("    vice.java").find((c) => c.joined)?.path).toBe("src/main/PublishedCampaignService.java");
  });

  it("joins a path wrapped inside a table cell until a rule", () => {
    const scanner = new PathScanner(() => COLUMNS);
    scanner.scan(tableRow("1", "2025-01", "a1b2c3d4", "src/main/acme/FunctionSco"));
    const second = tableRow("", "-15", "e5f", "reBenchmark.java:7");
    expect(scanner.scan(second).find((c) => c.joined)).toMatchObject({
      path: "src/main/acme/FunctionScoreBenchmark.java",
      line: 7,
    });

    const ruled = new PathScanner(() => COLUMNS);
    ruled.scan(tableRow("1", "2025-01", "a1b2c3d4", "src/main/acme/FunctionSco"));
    ruled.scan("  ├─────┼─────────┼──────────┼───────────────────────────┤");
    expect(ruled.scan(tableRow("", "-15", "e5f", "reBenchmark.java")).some((c) => c.joined)).toBe(false);
  });

  it("resolves relative paths against the project directory", () => {
    expect(resolvePath("src/../README.md", "/work/app")).toBe("/work/app/README.md");
    expect(resolvePath("/opt/x", "/work/app")).toBe("/opt/x");
  });
});

describe("image paste", () => {
  it("names the image by the local time and types its path", async () => {
    const { pasteName, typedPath, imageOf } = await import("./imagePaste");
    expect(pasteName(new Date(2026, 9, 27, 10, 15, 3), 1)).toBe("20261027-101503-1");
    expect(typedPath("/tmp/hole-idea-paste/a.png", true)).toBe("\u001b[200~/tmp/hole-idea-paste/a.png\u001b[201~");
    expect(typedPath("/tmp/hole-idea-paste/a.png", false)).toBe("/tmp/hole-idea-paste/a.png");
    const png = new File(["x"], "a.png", { type: "image/png" });
    const data = {
      items: [
        { kind: "string", type: "text/plain", getAsFile: () => null },
        { kind: "file", type: "image/png", getAsFile: () => png },
      ],
    } as unknown as DataTransfer;
    expect(imageOf(data)).toBe(png);
    expect(imageOf({ items: [] } as unknown as DataTransfer)).toBeUndefined();
    expect(imageOf(null)).toBeUndefined();
  });
});

describe("web links", () => {
  const urls = (line: string) => scanUrls(line).map((c) => [line.slice(c.start, c.end), c.url]);

  it("finds http and https URLs with their path, query and fragment", () => {
    const line = "See https://example.com/docs/a_b-c?x=1&y=%20#top and http://localhost:8080/login now";
    expect(urls(line)).toEqual([
      ["https://example.com/docs/a_b-c?x=1&y=%20#top", "https://example.com/docs/a_b-c?x=1&y=%20#top"],
      ["http://localhost:8080/login", "http://localhost:8080/login"],
    ]);
  });

  it("leaves out the punctuation of the sentence and a bracket the URL does not open", () => {
    expect(urls("Open https://example.com/a.").map((u) => u[1])).toEqual(["https://example.com/a"]);
    expect(urls("(see https://example.com/a), then").map((u) => u[1])).toEqual(["https://example.com/a"]);
    expect(urls("https://en.wikipedia.org/wiki/Hole_(disambiguation)").map((u) => u[1])).toEqual([
      "https://en.wikipedia.org/wiki/Hole_(disambiguation)",
    ]);
    expect(urls("**https://example.com/x**").map((u) => u[1])).toEqual(["https://example.com/x"]);
    expect(urls('"https://example.com/q" or <https://example.com/r>').map((u) => u[1])).toEqual([
      "https://example.com/q",
      "https://example.com/r",
    ]);
  });

  it("stops at a table border and ignores other schemes and a bare scheme", () => {
    expect(urls("│ https://example.com/a │ b │").map((u) => u[1])).toEqual(["https://example.com/a"]);
    expect(urls("ftp://example.com file:///tmp/x https:// mailto:a@example.com")).toEqual([]);
  });

  it("accepts only http(s) URLs without whitespace up to the limit", () => {
    expect(isWebUrl("https://example.com/a")).toBe(true);
    expect(isWebUrl("HTTP://example.com")).toBe(true);
    expect(isWebUrl("file:///etc/passwd")).toBe(false);
    expect(isWebUrl("javascript:alert(1)")).toBe(false);
    expect(isWebUrl("https://example.com/a b")).toBe(false);
    expect(isWebUrl(`https://example.com/${"a".repeat(MAX_URL_LENGTH)}`)).toBe(false);
  });
});
