import { Table2 } from "lucide-react";
import { Body, ObjectHeader, PageEmpty } from "@/design";

export function Features(_props: { ws: string; id: string | null }) {
  return (
    <Body>
      <ObjectHeader title="Features" icon={Table2} />
      <PageEmpty icon={Table2} title="Feature store is not available yet">
        The feature store is not set up on this server yet.
      </PageEmpty>
    </Body>
  );
}
