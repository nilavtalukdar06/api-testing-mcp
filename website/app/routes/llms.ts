import { llmsText } from "~/lib/content.server";

export const loader = () =>
  new Response(llmsText(), {
    headers: { "Content-Type": "text/plain; charset=utf-8" },
  });
