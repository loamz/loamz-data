import { FeatureDetail } from "./FeatureDetail";
import { FeatureList } from "./FeatureList";

/** The feature store: the feature views of a workspace, and one of them. */
export function Features({ ws, id }: { ws: string; id: string | null }) {
  return id ? <FeatureDetail key={id} ws={ws} id={id} /> : <FeatureList ws={ws} />;
}
