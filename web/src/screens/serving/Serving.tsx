import type { Me } from "@/api";
import { ServingDetail } from "./ServingDetail";
import { ServingList } from "./ServingList";

/** Online model serving: the endpoints of a workspace, and one of them. */
export function Serving({ ws, id, me }: { ws: string; id: string | null; me: Me | undefined }) {
  return id ? <ServingDetail key={id} ws={ws} id={id} me={me} /> : <ServingList ws={ws} />;
}
