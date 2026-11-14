import { Code2 } from "lucide-react";
import { Page, PageEmpty } from "@/design";

/** Where the editor lives, set by whoever runs the server (`VITE_IDE_URL`): a VS Code in the browser (OpenVSCode Server) with its own terminal and git. */
const IDE_URL = import.meta.env.VITE_IDE_URL as string | undefined;

/** The Workspace: the person's code, folders and git repositories, in an embedded editor service. */
export function Workspace({ ws }: { ws: string; me?: unknown }) {
  if (!IDE_URL) {
    return (
      <Page title="Workspace">
        <PageEmpty icon={Code2} title="The editor is not set up on this server">
          An administrator starts the editor service (OpenVSCode Server) and tells the console where it is.
        </PageEmpty>
      </Page>
    );
  }
  return <iframe title={`Workspace editor for ${ws}`} src={IDE_URL} className="h-full w-full border-0 bg-background" allow="clipboard-read; clipboard-write; fullscreen" />;
}

export default Workspace;
