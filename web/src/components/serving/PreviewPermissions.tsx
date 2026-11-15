import { useState } from "react";
import { Button, DataTable, Input, Select, type Column } from "@/design";
import * as preview from "@/mocks/serving";

/** Preview data only. Real permissions use the catalog's AccessList. */
export function PreviewPermissions({ id }: { id: string }) {
  const [rows, setRows] = useState(() => preview.previewGrants(id));
  const [name, setName] = useState("");
  const [role, setRole] = useState<preview.PreviewGrant["role"]>("Reader");
  const columns: Column<preview.PreviewGrant>[] = [
    { key: "name", header: "Person or group", width: "fill", cell: (row) => row.principal },
    { key: "role", header: "Role", cell: (row) => row.role },
    { key: "remove", header: "", cell: (row) => <Button variant="secondary" size="sm" onClick={() => { preview.removePreviewGrant(id, row.principal); setRows(preview.previewGrants(id)); }}>Remove</Button> },
  ];
  return <div className="flex flex-col gap-3">
    <p className="text-sm text-muted">Preview only. Changes here do not grant access.</p>
    <DataTable columns={columns} rows={rows} rowKey={(row) => row.principal} empty="No preview grants." />
    <div className="flex flex-wrap items-center gap-2">
      <Input aria-label="Person or group" placeholder="Person or group" value={name} onChange={(event) => setName(event.target.value)} />
      <Select aria-label="Role" value={role} onValueChange={(value) => setRole(value as preview.PreviewGrant["role"])} options={[{ value: "Reader", label: "Reader" }, { value: "Contributor", label: "Contributor" }, { value: "Owner", label: "Owner" }]} />
      <Button variant="primary" disabled={!name.trim()} onClick={() => { preview.setPreviewGrant(id, name, role); setRows(preview.previewGrants(id)); setName(""); }}>Add</Button>
    </div>
  </div>;
}
