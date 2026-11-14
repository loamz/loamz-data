import { Registry } from "./Registry";

export function Model(props: { ws: string; id: string }) {
  return <Registry {...props} prompt={false} />;
}
