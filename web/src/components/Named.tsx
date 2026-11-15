import * as api from "@/api";
import { kindIcon } from "@/kinds";

/** An object's icon and name, as a link-looking cell in a list. */
export function Named({ kind, name }: { kind: api.Kind; name: string }) {
  const Icon = kindIcon[kind];
  return (
    <span className="inline-flex min-w-0 items-center gap-2">
      <Icon className="shrink-0 text-muted" aria-hidden />
      <span className="truncate font-medium text-accent">{name}</span>
    </span>
  );
}
