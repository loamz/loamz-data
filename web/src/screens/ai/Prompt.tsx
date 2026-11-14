import { Registry } from "./Registry";

export function Prompt(props: { ws: string; id: string }) {
  return <Registry {...props} prompt />;
}
