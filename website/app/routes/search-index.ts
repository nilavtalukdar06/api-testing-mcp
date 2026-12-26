import { searchEntries } from "~/lib/content.server";

export const loader = () => Response.json(searchEntries());
