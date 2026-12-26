import { site } from "./site";

export function pageMeta(title: string, description: string) {
  return [
    { title },
    { name: "description", content: description },
    { property: "og:title", content: title },
    { property: "og:description", content: description },
    { property: "og:type", content: "website" },
    { name: "twitter:card", content: "summary" },
  ];
}

export function docMeta(page: { title: string; description: string }) {
  return pageMeta(`${page.title} | ${site.name}`, page.description);
}
