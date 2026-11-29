import { Box, Database, ExternalLink, Sparkles } from "lucide-react";
import { useState, type FormEvent } from "react";
import { useLoad } from "@/hooks";
import { Badge, Body, Button, DetailBlock, Input, ObjectHeader, Page, PageEmpty, Select, toast } from "@/design";
import { go } from "@/route";
import { deletePromptAlias, registryDetails, resolveCatalogObject, setPromptAlias } from "./api";
import { mapRegistry, type RegistryDetails, type RegistryVersion } from "./model";

export function Registry({ ws, id, prompt }: { ws: string; id: string; prompt: boolean }) {
  const [alias, setAlias] = useState("");
  const [version, setVersion] = useState("");
  const [saving, setSaving] = useState(false);
  const loaded = useLoad(async () => {
    const { item, name } = await resolveCatalogObject(ws, id, prompt ? "prompt" : "model");
    const details = await registryDetails(ws, name);
    return { item, name, details: mapRegistry(details.model, details.versions, prompt) };
  }, `${ws}:${id}:${prompt}`);

  if (loaded.error && !loaded.data) {
    return (
      <Page title="Not found" onBack={() => go({ screen: "catalog", ws, id: null })}>
        <PageEmpty icon={Database} title={`This ${prompt ? "prompt" : "model"} isn't here, or you can't see it`}>{loaded.error.message}</PageEmpty>
      </Page>
    );
  }
  if (!loaded.data) return <Body><p className="text-sm text-muted">Loading {prompt ? "prompt" : "model"}…</p></Body>;

  const { item, details, name: registryName } = loaded.data;
  const versions = [...details.versions].sort((a, b) => Number(b.version) - Number(a.version));
  const selectedVersion = versions.some((entry) => entry.version === version) ? version : versions[0]?.version ?? "";
  const refresh = loaded.reload;

  const saveAlias = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = alias.trim();
    const versionNumber = Number(selectedVersion);
    if (!name || !Number.isSafeInteger(versionNumber) || versionNumber < 1) return;
    setSaving(true);
    try {
      await setPromptAlias(ws, registryName, name, versionNumber);
      setAlias("");
      refresh();
    } catch (error) {
      toast.error("Could not set the alias", error instanceof Error ? error.message : "The request failed.");
    } finally {
      setSaving(false);
    }
  };

  const removeAlias = async (name: string) => {
    setSaving(true);
    try {
      await deletePromptAlias(ws, registryName, name);
      refresh();
    } catch (error) {
      toast.error("Could not delete the alias", error instanceof Error ? error.message : "The request failed.");
    } finally {
      setSaving(false);
    }
  };

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Catalog", onClick: () => go({ screen: "catalog", ws, id: item.parent_id || null }) }]}
        icon={prompt ? Sparkles : Box}
        title={item.name}
        actions={
          <>
            <Badge>{prompt ? "Prompt" : "Model"}</Badge>
            <Button variant="secondary" size="sm" onClick={() => go({ screen: "mlflow-view", ws, to: `${prompt ? "prompts" : "models"}/${registryName}`, genai: !!prompt })}>
              <ExternalLink /> Open in MLflow
            </Button>
          </>
        }
      />
      {loaded.error && <p role="alert" className="text-sm text-danger">{loaded.error.message}</p>}
      <div className="grid gap-6 xl:grid-cols-[minmax(0,1.4fr)_minmax(18rem,1fr)]">
        <VersionList versions={versions} prompt={prompt} />
        <div className="flex flex-col gap-5">
          <AliasList aliases={details.aliases} prompt={prompt} saving={saving} onRemove={(name) => void removeAlias(name)} />
          {prompt && versions.length > 0 && (
            <DetailBlock title="Set an alias">
              <form className="flex flex-col gap-3" onSubmit={(event) => void saveAlias(event)}>
                <label className="flex flex-col gap-1 text-xs text-muted">
                  Alias
                  <Input value={alias} onChange={(event) => setAlias(event.target.value)} required maxLength={255} />
                </label>
                <label className="flex flex-col gap-1 text-xs text-muted">
                  Version
                  <Select aria-label="Prompt version" value={selectedVersion} onValueChange={setVersion} options={versions.map((entry) => ({ value: entry.version, label: `Version ${entry.version}` }))} />
                </label>
                <Button type="submit" variant="primary" disabled={saving || !alias.trim()}>Set alias</Button>
              </form>
            </DetailBlock>
          )}
        </div>
      </div>
    </Body>
  );
}

function VersionList({ versions, prompt }: { versions: RegistryVersion[]; prompt: boolean }) {
  return (
    <section className="flex flex-col gap-2">
      <h2 className="text-sm font-semibold">Versions</h2>
      {versions.length === 0 ? (
        <PageEmpty icon={Box} title="No versions yet" />
      ) : (
        <ul className="flex flex-col gap-3">
          {versions.map((entry) => (
            <li key={entry.version} className="rounded-xl border border-border bg-background/40 p-4">
              <div className="flex items-center gap-2">
                <h3 className="font-medium">Version {entry.version}</h3>
                <Badge tone={entry.status === "READY" ? "success" : "neutral"}>{entry.status}</Badge>
                <span className="ml-auto text-xs text-muted">{entry.createdAt ? new Date(entry.createdAt).toLocaleString() : "—"}</span>
              </div>
              {prompt && (
                entry.template === null ? (
                  <p className="mt-3 text-xs text-muted">No template text was saved for this version.</p>
                ) : (
                  <pre className="mt-3 overflow-auto whitespace-pre-wrap rounded-lg bg-card p-3 text-sm">{entry.template}</pre>
                )
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function AliasList({ aliases, prompt, saving, onRemove }: { aliases: RegistryDetails["aliases"]; prompt: boolean; saving: boolean; onRemove: (name: string) => void }) {
  return (
    <DetailBlock title="Aliases">
      {aliases.length === 0 ? <p className="text-xs text-muted">No aliases set.</p> : (
        <ul className="flex flex-col gap-2">
          {aliases.map((entry) => (
            <li key={entry.alias} className="flex items-center gap-2">
              <Badge tone="accent">{entry.alias}</Badge>
              <span className="text-xs text-muted">Version {entry.version}</span>
              {prompt && <Button variant="danger" size="sm" disabled={saving} onClick={() => onRemove(entry.alias)}>Delete</Button>}
            </li>
          ))}
        </ul>
      )}
    </DetailBlock>
  );
}
