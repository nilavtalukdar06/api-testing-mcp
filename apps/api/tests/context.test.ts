import { expect, test } from "bun:test";
import { openPages, pickPages } from "../src/context";
import type { Page } from "../src/search";

const page = (url: string, size = 10): Page => ({
  url,
  title: url,
  description: "",
  headings: [],
  content: "x".repeat(size),
});
const urls = (pages: Page[]) => pages.map(({ url }) => url);

test("a page that every query finds comes first", () => {
  const pages = ["a", "b", "c"].map((url) => page(url));
  const picked = pickPages(pages, [
    ["a", "b"],
    ["c", "b"],
  ]);
  expect(urls(picked)[0]).toBe("b");
});

test("a page that does not fit is skipped, not cut", () => {
  const pages = [page("a", 15_000), page("b", 15_000), page("c", 1000)];
  expect(urls(pickPages(pages, [["a", "b", "c"]]))).toEqual(["a", "c"]);
});

test("the overview and unknown pages are not picked", () => {
  const pages = [page("/docs/introduction"), page("a")];
  const ranking = ["/docs/introduction", "/docs/removed", "a"];
  expect(urls(pickPages(pages, [ranking]))).toEqual(["a"]);
});

test("opening pages skips the ones the model has", () => {
  const pages = [page("/docs/a"), page("/docs/b")];
  const urls = ["/docs/a#one", "/docs/b.md", "/docs/c"];
  expect(openPages(pages, [pages[0]!], urls)).toBe(
    [
      "You already have /docs/a in full",
      '<page url="/docs/b">\nxxxxxxxxxx\n</page>',
      "There is no page at /docs/c",
    ].join("\n"),
  );
});
