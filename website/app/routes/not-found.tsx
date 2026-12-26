import { NotFound } from "~/components/not-found";
import { pageMeta } from "~/lib/meta";
import { site } from "~/lib/site";

export const meta = () =>
  pageMeta(`Page not found | ${site.name}`, "This page does not exist.");

export default NotFound;
