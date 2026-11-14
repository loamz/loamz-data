import {
  ArrowDownToLine,
  Briefcase,
  ChevronDown,
  Plus,
  Table2,
  TerminalSquare,
} from "lucide-react";
import React, { useState } from "react";
import {
  Button,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  Tooltip,
} from "@/design";
import { ImportDialog } from "./ImportDialog";
import { NewJob } from "./NewJob";
import { go } from "@/route";
import { blank, load, save } from "@/sqlTabs";

export function NewMenu({ ws, collapsed = false }: { ws: string; collapsed?: boolean }) {
  const [jobOpen, setJobOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [importSource, setImportSource] = useState<"volume" | "address">("volume");
  const [importMode, setImportMode] = useState<"create" | "append" | "replace">("create");

  const handleNewQuery = () => {
    const state = load(ws);
    const t = blank(`Query ${state.tabs.length + 1}`);
    save(ws, { tabs: [...state.tabs, t], active: t.id });
    go({ screen: "sql", ws });
  };

  const handleNewJob = () => {
    setJobOpen(true);
  };

  const handleIngest = () => {
    setImportSource("address");
    setImportMode("create");
    setImportOpen(true);
  };

  const handleTable = () => {
    setImportSource("volume");
    setImportMode("create");
    setImportOpen(true);
  };

  const triggerButton = (
    <Button
      variant="primary"
      size="md"
      className="w-full justify-between px-2.5 font-semibold group-[.w-12]/side:justify-center group-[.w-12]/side:px-0"
      aria-label="New"
    >
      <span className="inline-flex items-center gap-2">
        <Plus className="size-4 shrink-0" />
        <span className="group-[.w-12]/side:hidden">New</span>
      </span>
      <ChevronDown className="size-3.5 opacity-70 group-[.w-12]/side:hidden" />
    </Button>
  );

  return (
    <>
      <div className="px-1.5 pt-2 pb-1">
        <Menu>
          <MenuTrigger asChild>
            {triggerButton}
          </MenuTrigger>
          <MenuContent align="start" className="w-48">
            <MenuItem onSelect={handleNewQuery}>
              <TerminalSquare className="size-4" /> SQL query
            </MenuItem>
            <MenuItem onSelect={handleNewJob}>
              <Briefcase className="size-4" /> Job
            </MenuItem>
            <MenuItem onSelect={handleIngest}>
              <ArrowDownToLine className="size-4" /> Ingest
            </MenuItem>
            <MenuItem onSelect={handleTable}>
              <Table2 className="size-4" /> Table
            </MenuItem>
          </MenuContent>
        </Menu>
      </div>

      <NewJob
        ws={ws}
        open={jobOpen}
        onOpenChange={setJobOpen}
        onStarted={(r) => go({ screen: "run", ws, id: r.id })}
      />
      <ImportDialog
        ws={ws}
        open={importOpen}
        onOpenChange={setImportOpen}
      />
    </>
  );
}
