import { KeyRound, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import * as api from "@/api";
import {
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Select,
  confirmAction,
  toast,
} from "@/design";

/** Git access: the token a person types once for a git host, so `git clone` and `git push` in their editor just work. It is kept in the vault;
 * the editor asks for it with its own token (`git-credential-loamz`), and only this page can save or remove one. */
export function GitAccess({ ws }: { ws: string }) {
  const [open, setOpen] = useState(false);
  const [saved, setSaved] = useState<api.GitSignIn[]>([]);
  const [hosts, setHosts] = useState<string[]>([]);
  const [host, setHost] = useState("");
  const [username, setUsername] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    api.gitSignIns(ws).then(
      (r) => {
        setSaved(r.items);
        setHosts(r.hosts);
        setHost((h) => h || r.hosts[0] || "");
      },
      (e: unknown) =>
        toast.error(
          "Could not load git access",
          e instanceof Error ? e.message : "",
        ),
    );
  }, [ws]);
  useEffect(() => {
    if (open) load();
  }, [open, load]);

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await api.saveGitSignIn(ws, host, username.trim(), token.trim());
      toast.success(`Saved for ${host}`);
      setToken("");
      load();
    } catch (err) {
      toast.error("Could not save", err instanceof Error ? err.message : "");
    } finally {
      setBusy(false);
    }
  };
  const remove = async (h: string) => {
    if (
      !(await confirmAction({
        title: `Remove your sign-in for ${h}?`,
        description: "Git in your editor will ask for a password again.",
        confirmLabel: "Remove",
      }))
    )
      return;
    try {
      await api.removeGitSignIn(ws, h);
      load();
    } catch (err) {
      toast.error("Could not remove", err instanceof Error ? err.message : "");
    }
  };

  return (
    <>
      <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
        <KeyRound /> Git access
      </Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent
          title="Git access"
          description="A token for your git host, saved once. Git in your editor uses it to clone and push; nobody else can read it, and it is never shown again."
        >
          {saved.length > 0 && (
            <ul className="mb-3 flex flex-col gap-1 text-sm">
              {saved.map((s) => (
                <li
                  key={s.host}
                  className="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-1.5"
                >
                  <span>
                    <span className="font-medium">{s.host}</span>{" "}
                    <span className="text-muted">as {s.username}</span>
                  </span>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Remove ${s.host}`}
                    onClick={() => void remove(s.host)}
                  >
                    <Trash2 />
                  </Button>
                </li>
              ))}
            </ul>
          )}
          <form className="flex flex-col gap-2" onSubmit={(e) => void save(e)}>
            <Select
              aria-label="Git host"
              value={host}
              onValueChange={setHost}
              options={hosts.map((h) => ({ value: h, label: h }))}
            />
            <Input
              aria-label="User name"
              placeholder="User name on that host"
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              autoComplete="off"
            />
            <Input
              aria-label="Token"
              type="password"
              placeholder="Personal access token"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              autoComplete="off"
            />
            <DialogFooter>
              <Button
                type="button"
                variant="secondary"
                onClick={() => setOpen(false)}
              >
                Close
              </Button>
              <Button
                type="submit"
                variant="primary"
                disabled={busy || !host || !username.trim() || !token.trim()}
              >
                {saved.some((s) => s.host === host) ? "Replace" : "Save"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </>
  );
}
