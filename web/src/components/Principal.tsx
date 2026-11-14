import { usePerson } from "@/people";
import { parsePrincipal, principalIcon, principalLabel } from "@/principals";

/** A person, group or service principal, with its icon. */
export function Principal({ id: given, showEmail }: { id: string; showEmail?: boolean }) {
  // Some answers name a person by the bare subject, with no `user:` in front.
  const id = given.includes(":") ? given : `user:${given}`;
  const Icon = principalIcon[parsePrincipal(id).type];
  const person = usePerson(id);
  return (
    <span className="inline-flex min-w-0 items-center gap-2" title={person?.email ? `${person.name} · ${person.email}` : id}>
      <Icon className="shrink-0 text-muted" aria-hidden />
      <span className="truncate text-sm text-foreground">{person?.name ?? principalLabel(id)}</span>
      {showEmail && person?.email && <span className="truncate text-xs text-muted">{person.email}</span>}
    </span>
  );
}
