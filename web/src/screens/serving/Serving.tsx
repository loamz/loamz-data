import { Cpu } from "lucide-react";
import { Body, ObjectHeader, PageEmpty } from "@/design";

export function Serving(_props: { ws: string; id: string | null }) {
  return (
    <Body>
      <ObjectHeader title="Serving" icon={Cpu} />
      <PageEmpty icon={Cpu} title="Model serving is not available yet">
        Online model serving is not set up on this server yet.
      </PageEmpty>
    </Body>
  );
}
