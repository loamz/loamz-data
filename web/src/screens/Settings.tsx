import { Building2, Bot, Database, KeyRound, Lock, Plug, Trash2, UserMinus, UserPlus, Users, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Badge, Body, Button, DataTable, Dialog, DialogContent, DialogFooter, Input, ObjectHeader, Page, PageEmpty, Select, SidebarItem, confirmAction, toast, type Column } from "@/design";
import * as api from "@/api";
import { Invitation } from "@/components/Invitation";
import { Principal } from "@/components/Principal";
import { PrincipalField } from "@/components/PrincipalField";
import { ShownOnce } from "@/components/ShownOnce";
import { useLoad } from "@/hooks";
import { hrefOf, navigate, type Route, type SettingsTab } from "@/route";
import { ROLES, type WsRole } from "@/roles";
import { centralOrigin } from "@/site";

const ROLE_OPTIONS = ROLES.map(({ value, label }) => ({ value, label }));

/** A workspace's members and what they are entitled to. For the workspace's admins. */
export function Settings({ ws, tab }: { ws: string; tab: SettingsTab; me: api.Me | undefined }) {
  const w = useLoad(() => api.workspace(ws), ws);
  const here = w.data;
  if (w.error) {
    return (
      <Page title="Workspace">
        <PageEmpty icon={Trash2} title="This workspace isn't here, or you are not part of it">{w.error.message}</PageEmpty>
      </Page>
    );
  }
  if (!here) return <Page title="Workspace settings">{null}</Page>;
  if (!here.admin) {
    return (
      <Body>
        <PageEmpty icon={UserMinus} title="Only admins can change this">
          Ask an admin of {here.name}.
        </PageEmpty>
      </Body>
    );
  }
  // Renaming and deleting belong to account admins; for anyone else that page is not offered, and its address shows the first one.
  const sections: { tab: SettingsTab; label: string; icon: LucideIcon }[] = [
    { tab: "members", label: "Members", icon: Users },
    { tab: "principals", label: "Service principals", icon: Bot },
    { tab: "secrets", label: "Secrets for jobs", icon: Lock },
    { tab: "connections", label: "Connections", icon: Plug },
    { tab: "storage", label: "Storage", icon: Database },
    { tab: "entitlements", label: "Entitlements", icon: KeyRound },
    ...(here.account_admin ? [{ tab: "workspace" as const, label: "Workspace", icon: Building2 }] : []),
  ];
  const now = sections.find((s) => s.tab === tab)?.tab ?? "members";
  const to = (t: SettingsTab): Route => ({ screen: "settings", ws, tab: t });
  return (
    <Body>
      <ObjectHeader crumbs={[{ label: "Workspace settings" }]} title={here.name} />
      <div className="flex flex-col gap-3 md:flex-row md:gap-6">
        <nav aria-label="Settings" className="flex shrink-0 gap-0.5 overflow-x-auto md:w-44 md:flex-col">
          {sections.map((s) => (
            <SidebarItem key={s.tab} icon={s.icon} active={s.tab === now} href={hrefOf(to(s.tab))} onClick={navigate(to(s.tab))}>
              {s.label}
            </SidebarItem>
          ))}
        </nav>
        <div className="min-w-0 max-w-3xl flex-1">
          {now === "members" && <Members ws={ws} orgId={here.org_id} />}
          {now === "principals" && <ServicePrincipals ws={ws} />}
          {now === "secrets" && <RunSecrets ws={ws} />}
          {now === "connections" && <Connections ws={ws} />}
          {now === "storage" && <Storage ws={ws} />}
          {now === "entitlements" && <Entitlements ws={ws} />}
          {now === "workspace" && <Danger ws={ws} workspace={here} />}
        </div>
      </div>
    </Body>
  );
}

/** One page of the settings: its name and one line on what it does, then the form and the list. */
function Section({ title, note, children }: { title: string; note: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3">
      <div>
        <h2 className="text-base font-semibold">{title}</h2>
        <p className="text-sm text-muted">{note}</p>
      </div>
      {children}
    </section>
  );
}

/** Secrets for jobs: a database password or an API key a pipeline needs and its code must not hold. Write-only: saved once, never shown. */
function RunSecrets({ ws }: { ws: string }) {
  const list = useLoad(() => api.runSecrets(ws), ws);
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const columns: Column<api.RunSecret>[] = [
    { key: "name", header: "Name", width: "fill", cell: (s) => <span className="font-mono text-xs">{s.name}</span> },
    { key: "env", header: "In a job", cell: (s) => <span className="font-mono text-xs text-muted">loamz.secret("{s.name}")</span> },
    {
      key: "actions",
      header: "",
      cell: (s) => (
        <Button
          variant="ghost"
          size="sm"
          onClick={async () => {
            if (!(await confirmAction({ title: `Remove ${s.name}?`, description: "Jobs that ask for it can no longer be submitted.", confirmLabel: "Remove" }))) return;
            try {
              await api.deleteRunSecret(ws, s.name);
              list.reload();
            } catch (err) {
              toast.error("Could not remove it", (err as Error).message);
            }
          }}
        >
          Remove
        </Button>
      ),
    },
  ];
  return (
    <Section title="Secrets for jobs" note="A database password or an API key a pipeline needs. Save it here once: it is kept in the vault and never shown again. A job asks for it by name (secrets=[...] or --secret) and reads it with loamz.secret(name); anyone who can run jobs here can use it, and it is scrubbed from the job's output.">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            await api.saveRunSecret(ws, name.trim(), value);
            toast.success(`Saved ${name.trim()}`);
            setName("");
            setValue("");
            list.reload();
          } catch (err) {
            toast.error("Could not save it", (err as Error).message);
          }
        }}
      >
        <Input className="w-full sm:w-48" placeholder="pg_password" aria-label="Secret name" value={name} onChange={(e) => setName(e.target.value)} autoComplete="off" />
        <Input className="w-full sm:w-64" type="password" placeholder="Value" aria-label="Secret value" value={value} onChange={(e) => setValue(e.target.value)} autoComplete="off" />
        <Button variant="primary" type="submit" disabled={!name.trim() || !value}>
          Save
        </Button>
      </form>
      <DataTable columns={columns} rows={list.data ?? []} rowKey={(s) => s.name} count={`${(list.data ?? []).length} secrets`} empty="No secrets yet." />
    </Section>
  );
}

function Storage({ ws }: { ws: string }) {
  const credentials = useLoad(() => api.storageCredentials(ws), ws);
  const locations = useLoad(() => api.storageLocations(ws), ws);
  const [cred, setCred] = useState({ name: "", endpoint: "", keyId: "", secret: "" });
  const [loc, setLoc] = useState({ name: "", credential: "", bucket: "", prefix: "" });
  const names = Object.fromEntries((credentials.data ?? []).map((c) => [c.id, c.name]));
  const fail = (what: string) => (err: unknown) => toast.error(what, (err as Error).message);
  const credentialColumns: Column<api.StorageCredential>[] = [
    { key: "name", header: "Name", width: "fill", cell: (c) => c.name },
    { key: "endpoint", header: "Store", cell: (c) => <span className="font-mono text-xs text-muted">{c.endpoint}</span> },
    { key: "vending", header: "Provider", cell: (c) => c.provider },
    {
      key: "remove",
      header: "",
      cell: (c) => (
        <Button variant="ghost" size="sm" onClick={() => api.deleteStorageCredential(ws, c.id).then(credentials.reload).catch(fail("Could not delete it"))}>
          Delete
        </Button>
      ),
    },
  ];
  const locationColumns: Column<api.StorageLocation>[] = [
    { key: "name", header: "Name", width: "fill", cell: (l) => l.name },
    { key: "where", header: "Where", cell: (l) => <span className="font-mono text-xs text-muted">{`${l.bucket}/${l.prefix}`}</span> },
    { key: "credential", header: "Credential", cell: (l) => names[l.credential_id] ?? l.credential_id },
    {
      key: "remove",
      header: "",
      cell: (l) => (
        <Button variant="ghost" size="sm" onClick={() => api.deleteStorageLocation(ws, l.id).then(locations.reload).catch(fail("Could not delete it"))}>
          Delete
        </Button>
      ),
    },
  ];
  return (
    <div className="flex flex-col gap-8">
      <Section title="Credentials" note="Connect to RustFS. Keys are stored in the vault and cannot be read back.">
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            try {
              await api.createStorageCredential(ws, {
                name: cred.name.trim(),
                endpoint: cred.endpoint.trim(),
                region: "",
                provider: "rustfs",
                secret: { kind: "sts", access_key_id: cred.keyId, secret_access_key: cred.secret },
              });
              setCred({ ...cred, name: "", keyId: "", secret: "" });
              credentials.reload();
            } catch (err) {
              fail("Could not add it")(err);
            }
          }}
        >
          <Input className="w-40" placeholder="Name" aria-label="Credential name" value={cred.name} onChange={(e) => setCred({ ...cred, name: e.target.value })} />
          <Input className="w-56" placeholder="Endpoint, https://…" aria-label="Endpoint" value={cred.endpoint} onChange={(e) => setCred({ ...cred, endpoint: e.target.value })} />
          <Input className="w-52" type="password" autoComplete="off" placeholder="Access key ID" aria-label="Access key ID" value={cred.keyId} onChange={(e) => setCred({ ...cred, keyId: e.target.value })} />
          <Input className="w-52" type="password" autoComplete="off" placeholder="Secret access key" aria-label="Secret access key" value={cred.secret} onChange={(e) => setCred({ ...cred, secret: e.target.value })} />
          <Button variant="primary" type="submit" disabled={!cred.name.trim() || !cred.endpoint.trim() || !cred.keyId.trim() || !cred.secret.trim()}>
            Add
          </Button>
        </form>
        <DataTable columns={credentialColumns} rows={credentials.data ?? []} rowKey={(c) => c.id} count={`${(credentials.data ?? []).length} credentials`} empty="No credentials yet." />
      </Section>
      <Section title="Locations" note="The buckets, or folders of them, this workspace may use. Locations never overlap, in any workspace.">
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            try {
              await api.createStorageLocation(ws, { name: loc.name.trim(), credential_id: loc.credential, bucket: loc.bucket.trim(), prefix: loc.prefix.trim() });
              setLoc({ ...loc, name: "", prefix: "" });
              locations.reload();
            } catch (err) {
              fail("Could not add it")(err);
            }
          }}
        >
          <Input className="w-40" placeholder="Name" aria-label="Location name" value={loc.name} onChange={(e) => setLoc({ ...loc, name: e.target.value })} />
          <Select className="w-44" aria-label="Credential" placeholder="Credential" value={loc.credential} onValueChange={(v) => setLoc({ ...loc, credential: v })} options={(credentials.data ?? []).map((c) => ({ value: c.id, label: c.name }))} />
          <Input className="w-44" placeholder="Bucket" aria-label="Bucket" value={loc.bucket} onChange={(e) => setLoc({ ...loc, bucket: e.target.value })} />
          <Input className="w-44" placeholder="Folder (optional)" aria-label="Folder" value={loc.prefix} onChange={(e) => setLoc({ ...loc, prefix: e.target.value })} />
          <Button variant="primary" type="submit" disabled={!loc.name.trim() || !loc.credential || !loc.bucket.trim()}>
            Add
          </Button>
        </form>
        <DataTable columns={locationColumns} rows={locations.data ?? []} rowKey={(l) => l.id} count={`${(locations.data ?? []).length} locations`} empty="No locations yet." />
      </Section>
    </div>
  );
}

function ServicePrincipals({ ws }: { ws: string }) {
  const list = useLoad(() => api.servicePrincipals(ws), ws);
  const [name, setName] = useState("");
  const [shown, setShown] = useState<{ name: string; token: string } | null>(null);
  const columns: Column<api.ServicePrincipal>[] = [
    { key: "name", header: "Name", width: "fill", cell: (p) => p.name },
    { key: "principal", header: "Principal", cell: (p) => <span className="font-mono text-xs text-muted">{p.principal}</span> },
    {
      key: "actions",
      header: "",
      cell: (p) => (
        <span className="flex gap-1">
          <Button
            variant="ghost"
            size="sm"
            onClick={async () => {
              if (!(await confirmAction({ title: `New token for ${p.name}?`, description: "The old token stops working at once.", confirmLabel: "Replace token" }))) return;
              try {
                setShown({ name: p.name, token: (await api.renewServicePrincipalToken(ws, p.id)).token });
              } catch (err) {
                toast.error("Could not renew it", (err as Error).message);
              }
            }}
          >
            New token
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={async () => {
              if (!(await confirmAction({ title: `Delete ${p.name}?`, description: "Its token stops working at once.", confirmLabel: "Delete" }))) return;
              try {
                await api.deleteServicePrincipal(ws, p.id);
                list.reload();
              } catch (err) {
                toast.error("Could not delete it", (err as Error).message);
              }
            }}
          >
            Delete
          </Button>
        </span>
      ),
    },
  ];
  return (
    <Section title="Service principals" note="An app or pipeline of this workspace (a BI tool, an ML app) that is not a person. It signs in with a token, works only here, and gets grants like anyone: name it as sp:<id>.">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            const made = await api.createServicePrincipal(ws, name.trim());
            setShown({ name: made.name, token: made.token });
            setName("");
            list.reload();
          } catch (err) {
            toast.error("Could not create it", (err as Error).message);
          }
        }}
      >
        <Input className="w-full sm:w-64" placeholder="Name, such as tableau" aria-label="Service principal name" value={name} onChange={(e) => setName(e.target.value)} />
        <Button variant="primary" type="submit" disabled={!name.trim()}>
          Create
        </Button>
      </form>
      <DataTable columns={columns} rows={list.data ?? []} rowKey={(p) => p.id} count={`${(list.data ?? []).length} service principals`} empty="No service principals yet." />
      <ShownOnce
        title={`Token for ${shown?.name ?? ""}`}
        description="It is shown once. Send it as a bearer token: Authorization: Bearer <token>."
        text={shown?.token ?? null}
        onClose={() => setShown(null)}
      />
    </Section>
  );
}

function Members({ ws, orgId }: { ws: string; orgId: string }) {
  const list = useLoad(() => api.members(ws), ws);
  const [email, setEmail] = useState("");
  const [name, setName] = useState("");
  const [role, setRole] = useState("user");
  const [busy, setBusy] = useState(false);
  const [invited, setInvited] = useState<api.Invited | null>(null);
  const columns: Column<api.Member>[] = [
    { key: "who", header: "Member", width: "fill", cell: (m) => <Principal id={m.principal} showEmail /> },
    {
      key: "role",
      header: "Role",
      cell: (m) => (
        <Select
          className="w-28"
          size="sm"
          aria-label={`Role of ${m.principal}`}
          value={m.role}
          onValueChange={async (r) => {
            try {
              await api.assignMember(ws, m.principal, r as WsRole);
              list.reload();
            } catch (err) {
              toast.error("Could not change the role", (err as Error).message);
            }
          }}
          options={ROLE_OPTIONS}
        />
      ),
    },
    {
      key: "remove",
      header: "",
      cell: (m) => (
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`Remove ${m.principal}`}
          onClick={async () => {
            if (!(await confirmAction({ title: "Remove from the workspace?", description: "They can no longer open it. Their access to data is unchanged.", confirmLabel: "Remove", danger: true }))) return;
            try {
              await api.removeMember(ws, m.principal);
              list.reload();
            } catch (err) {
              toast.error("Could not remove", (err as Error).message);
            }
          }}
        >
          <UserMinus />
        </Button>
      ),
    },
  ];
  return (
    <Section title="Members" note="People, groups and service principals assigned to this workspace. Admins manage it; users work in it.">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!email.trim() || !name.trim()) return;
          setBusy(true);
          try {
            const made = await api.addPerson(orgId, email.trim(), name.trim());
            await api.assignMember(ws, `user:${made.subject}`, role as WsRole);
            toast.success(`Assigned ${name.trim() || email.trim()}`);
            setEmail("");
            setName("");
            list.reload();
            if (made.temporary_password) {
              setInvited(made);
            }
          } catch (err) {
            toast.error("Could not assign", (err as Error).message);
          } finally {
            setBusy(false);
          }
        }}
      >
        <Input
          type="email"
          placeholder="Email"
          aria-label="Email"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          className="w-full sm:w-56"
        />
        <Input
          placeholder="Name"
          aria-label="Name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          className="w-full sm:w-44"
        />
        <Select className="w-32" aria-label="Role" value={role} onValueChange={setRole} options={ROLE_OPTIONS} />
        <Button variant="primary" type="submit" disabled={busy || !email.trim() || !name.trim()}>
          Assign
        </Button>
      </form>
      <DataTable columns={columns} rows={list.data ?? []} rowKey={(m) => m.principal} count={`${(list.data ?? []).length} assigned`} empty="Nobody is assigned yet." />
      <Invitation invited={invited} onClose={() => setInvited(null)} />
    </Section>
  );
}

function Entitlements({ ws }: { ws: string }) {
  const members = useLoad(() => api.members(ws), ws);
  const ent = useLoad(() => api.entitlements(ws), ws);
  const [who, setWho] = useState("");
  const [what, setWhat] = useState("");
  const available = ent.data?.available ?? [];
  const columns: Column<{ principal: string; entitlement: string }>[] = [
    { key: "who", header: "Member", width: "fill", cell: (e) => <Principal id={e.principal} /> },
    { key: "what", header: "Entitlement", cell: (e) => <Badge>{e.entitlement}</Badge> },
    {
      key: "take",
      header: "",
      cell: (e) => (
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`Take ${e.entitlement} from ${e.principal}`}
          onClick={async () => {
            await api.unentitle(ws, e.principal, e.entitlement).catch((err: Error) => toast.error("Could not take it", err.message));
            ent.reload();
          }}
        >
          <UserMinus />
        </Button>
      ),
    },
  ];
  return (
    <Section title="Entitlements" note="What a member may do here beyond opening it. Workspace admins have them all.">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            await api.entitle(ws, who, what);
            ent.reload();
          } catch (err) {
            toast.error("Could not give it", (err as Error).message);
          }
        }}
      >
        <Select className="w-full sm:w-64" aria-label="Member" placeholder="Member" value={who} onValueChange={setWho} options={(members.data ?? []).map((m) => ({ value: m.principal, label: m.principal }))} />
        <Select className="w-44" aria-label="Entitlement" placeholder="Entitlement" value={what} onValueChange={setWhat} options={available.map((a) => ({ value: a, label: a }))} />
        <Button variant="primary" type="submit" disabled={!who || !what}>
          Give
        </Button>
      </form>
      <DataTable columns={columns} rows={ent.data?.items ?? []} rowKey={(e) => `${e.principal}/${e.entitlement}`} count={`${(ent.data?.items ?? []).length} given`} empty="No entitlements given." />
    </Section>
  );
}

function Danger({ ws, workspace }: { ws: string; workspace: api.Workspace }) {
  const [name, setName] = useState(workspace.name);
  const owns = useLoad(() => api.list(ws, ""), `${ws}/owns`);
  const catalogsHere = owns.data?.length ?? 0;
  return (
    <Section title="Workspace" note="Only account admins can rename or delete a workspace. A workspace that owns catalogs cannot be deleted: drop them first.">
      <div className="flex flex-wrap items-center gap-2">
        <Input className="w-64" value={name} onChange={(e) => setName(e.target.value)} aria-label="Workspace name" />
        <Button
          disabled={!name.trim() || name === workspace.name}
          onClick={async () => {
            try {
              await api.renameWorkspace(ws, name);
              toast.success("Renamed");
              location.reload();
            } catch (e) {
              toast.error("Could not rename", (e as Error).message);
            }
          }}
        >
          Rename
        </Button>
      </div>
      <div className="flex items-center justify-between gap-3 rounded-lg border border-border p-3">
        <div>
          <h3 className="text-sm font-semibold">Delete this workspace</h3>
          <p className="text-sm text-muted">
            {catalogsHere > 0 ? `It owns ${catalogsHere} catalog${catalogsHere === 1 ? "" : "s"}. Drop ${catalogsHere === 1 ? "it" : "them"} first.` : "Everyone is unassigned and its settings go."}
          </p>
        </div>
        <Button
          variant="danger"
          disabled={catalogsHere > 0}
          onClick={async () => {
            if (!(await confirmAction({ title: `Delete ${workspace.name}?`, description: "People lose access to this workspace.", confirmLabel: "Delete", danger: true }))) return;
            try {
              await api.deleteWorkspace(ws);
              // The workspace is gone, so there is nothing here to stay on: go to the account site.
              location.assign(centralOrigin);
            } catch (e) {
              toast.error("Could not delete it", (e as Error).message);
            }
          }}
        >
          <Trash2 /> Delete
        </Button>
      </div>
    </Section>
  );
}

function Connections({ ws }: { ws: string }) {
  const list = useLoad(() => api.connections(ws), ws);
  const [name, setName] = useState("");
  const [host, setHost] = useState("");
  const [port, setPort] = useState("5432");
  const [database, setDatabase] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [tlsMode, setTlsMode] = useState<"require" | "disable">("require");
  const [allowedHosts, setAllowedHosts] = useState("");
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<{ name: string; res: api.ConnectionTestResult } | null>(null);
  const [rotating, setRotating] = useState<api.Connection | null>(null);
  const [newPassword, setNewPassword] = useState("");

  const runTest = async (connName: string) => {
    setTesting(connName);
    setTestResult(null);
    try {
      const res = await api.testConnection(ws, connName);
      setTestResult({ name: connName, res });
      if (res.ok) {
        toast.success(`${connName} connected`, res.version ?? res.message);
      } else {
        toast.error(`${connName} test failed`, res.message);
      }
      list.reload();
    } catch (err) {
      toast.error(`Could not test ${connName}`, (err as Error).message);
    } finally {
      setTesting(null);
    }
  };

  const columns: Column<api.Connection>[] = [
    { key: "name", header: "Name", width: "fill", cell: (c) => <span className="font-mono text-xs">{c.name}</span> },
    { key: "kind", header: "Kind", cell: (c) => <span className="text-xs uppercase text-muted">{c.kind}</span> },
    {
      key: "host",
      header: "Host",
      cell: (c) => <span className="font-mono text-xs text-muted">{c.host ?? "—"}{c.port ? `:${c.port}` : ""}</span>,
    },
    {
      key: "status",
      header: "Status",
      cell: (c) => (
        <Badge tone={c.status === "ok" ? "success" : c.status === "failed" ? "danger" : "neutral"}>
          {c.status ?? "untested"}
        </Badge>
      ),
    },
    {
      key: "actions",
      header: "",
      cell: (c) => (
        <div className="flex items-center justify-end gap-1">
          <Button variant="secondary" size="sm" disabled={testing === c.name} onClick={() => void runTest(c.name)}>
            {testing === c.name ? "Testing…" : "Test"}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setRotating(c);
              setNewPassword("");
            }}
          >
            Rotate password
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={async () => {
              if (!(await confirmAction({ title: `Delete ${c.name}?`, description: "Jobs and pipelines using this connection will fail.", confirmLabel: "Delete", danger: true }))) return;
              try {
                await api.deleteConnection(ws, c.name);
                if (testResult?.name === c.name) setTestResult(null);
                list.reload();
              } catch (err) {
                toast.error("Could not delete connection", (err as Error).message);
              }
            }}
          >
            Delete
          </Button>
        </div>
      ),
    },
  ];

  return (
    <Section title="Connections" note="External databases reached by jobs through the runner's egress door. Passwords are stored in OpenBao and never shown.">
      <form
        className="grid gap-2 sm:grid-cols-2"
        onSubmit={async (e) => {
          e.preventDefault();
          setSaving(true);
          try {
            const parsedPort = port.trim() ? Number(port.trim()) : undefined;
            const allowed = allowedHosts.split(",").map((s) => s.trim()).filter(Boolean);
            const created = await api.createConnection(ws, {
              name: name.trim(),
              kind: "postgres",
              host: host.trim(),
              port: parsedPort,
              database: database.trim() || undefined,
              username: username.trim() || undefined,
              password,
              tls_mode: tlsMode,
              allowed_hosts: allowed,
            });
            setName("");
            setHost("");
            setPort("5432");
            setDatabase("");
            setUsername("");
            setPassword("");
            setTlsMode("require");
            setAllowedHosts("");
            list.reload();
            toast.success("Connection saved", `${created.name} (${created.kind})`);
          } catch (err) {
            toast.error("Could not save connection", (err as Error).message);
          } finally {
            setSaving(false);
          }
        }}
      >
        <Input aria-label="Connection name" placeholder="pg_prod" value={name} onChange={(e) => setName(e.target.value)} />
        <Select
          aria-label="TLS mode"
          value={tlsMode}
          onValueChange={(v) => setTlsMode(v as "require" | "disable")}
          options={[
            { value: "require", label: "TLS required (verify)" },
            { value: "disable", label: "Plaintext (private only)" },
          ]}
        />
        <Input aria-label="Host" placeholder="db.example.com" value={host} onChange={(e) => setHost(e.target.value)} />
        <Input aria-label="Port" placeholder="5432" value={port} onChange={(e) => setPort(e.target.value)} />
        <Input aria-label="Database" placeholder="database" value={database} onChange={(e) => setDatabase(e.target.value)} />
        <Input aria-label="Username" placeholder="username" value={username} onChange={(e) => setUsername(e.target.value)} />
        <Input aria-label="Password" type="password" placeholder="password" value={password} onChange={(e) => setPassword(e.target.value)} />
        <Input aria-label="Allowed hosts" placeholder="allowed hosts (optional, comma-separated)" value={allowedHosts} onChange={(e) => setAllowedHosts(e.target.value)} />
        <div className="sm:col-span-2 flex items-center gap-2">
          <Button type="submit" variant="primary" disabled={saving || !name.trim() || !host.trim() || !password}>
            {saving ? "Saving…" : "Add connection"}
          </Button>
        </div>
      </form>

      {testResult && (
        <div className="rounded-lg border border-border bg-card p-3 text-xs">
          <div className="flex items-center justify-between gap-2">
            <span className="font-medium">
              Test result for <span className="font-mono">{testResult.name}</span>
            </span>
            <Badge tone={testResult.res.ok ? "success" : "danger"}>{testResult.res.ok ? "Connected" : "Failed"}</Badge>
          </div>
          {testResult.res.version && <p className="mt-1 font-mono text-muted">{testResult.res.version}</p>}
          {testResult.res.message && <p className="mt-1 text-muted">{testResult.res.message}</p>}
          {testResult.res.tables && testResult.res.tables.length > 0 && (
            <p className="mt-1 text-muted">Discovered {testResult.res.tables.length} table(s)</p>
          )}
        </div>
      )}

      <DataTable
        columns={columns}
        rows={list.data ?? []}
        rowKey={(c) => c.name}
        empty={list.error ? list.error.message : "No connections yet."}
      />

      <Dialog open={!!rotating} onOpenChange={(o) => !o && setRotating(null)}>
        <DialogContent title={`Rotate password for ${rotating?.name ?? ""}`} description="The new password is written to OpenBao as a new secret version.">
          <form
            className="mt-4 space-y-3"
            onSubmit={async (e) => {
              e.preventDefault();
              if (!rotating || !newPassword) return;
              try {
                await api.updateConnection(ws, rotating.name, {
                  kind: "postgres",
                  host: rotating.host ?? "",
                  port: rotating.port ?? undefined,
                  database: rotating.database,
                  username: rotating.username,
                  password: newPassword,
                  tls_mode: rotating.tls_mode === "disable" ? "disable" : "require",
                  allowed_hosts: rotating.allowed_hosts,
                });
                toast.success("Password rotated");
                setRotating(null);
                list.reload();
              } catch (err) {
                toast.error("Could not rotate password", (err as Error).message);
              }
            }}
          >
            <Input aria-label="New password" type="password" placeholder="New password" value={newPassword} onChange={(e) => setNewPassword(e.target.value)} />
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setRotating(null)}>Cancel</Button>
              <Button type="submit" variant="primary" disabled={!newPassword}>Save password</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Section>
  );
}
