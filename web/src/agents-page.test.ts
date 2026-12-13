import { describe, expect, it } from "vitest";
import { isChat } from "./components/AgentsArea";
import { hrefOf, parseRoute } from "./route";

const ws = "0123456789ab";
const placeAt = (address: string) => parseRoute(address, "workspace", ws);

describe("the Agents console's address", () => {
  it.each(["/chat?thread=t1", "/agents", "/agents?id=an%20id", "/workflows/run?id=r%2F1&x=a/b", "/settings"])("%s round-trips, so a reload and a shared link open the same place", (place) => {
    const route = { screen: "agents", ws, place } as const;
    expect(hrefOf(route)).toBe(`/ai${place}`);
    expect(placeAt(`/ai${place}`)).toEqual(route);
  });

  it("never names another site", () => {
    for (const address of ["/ai", "/ai/", "/ai?x=1", "//ai/evil.example", "/ai//evil.example"]) {
      expect(placeAt(address)).toEqual({ screen: "agents", ws, place: "/agents" });
    }
  });

  it("leaves MLflow's GenAI screens to MLflow", () => {
    expect(placeAt("/ai/mlflow?x=1")).toMatchObject({ screen: "mlflow-view" });
  });

  it("knows Chat, which stands without the second sidebar", () => {
    expect(["/chat", "/chat?thread=t1", "/chat/"].every(isChat)).toBe(true);
    expect(["/agents", "/chats", "/connections"].some(isChat)).toBe(false);
  });
});
