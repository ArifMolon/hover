// A small MCP server over stdio for the mcp_client tests.
// `--slow-start` waits 3 s before it answers initialize.
import { createInterface } from "node:readline";

const slowStart = process.argv.includes("--slow-start");
const text = (t) => ({ content: [{ type: "text", text: t }] });
const page1 = [
  {
    name: "read-notes",
    description: "Read the notes.",
    inputSchema: {
      type: "object",
      properties: {
        topic: { type: "string", description: "What to read about" },
        tags: { type: "array", items: { type: "string" } },
      },
      required: ["topic"],
    },
    annotations: { readOnlyHint: true },
  },
  {
    name: "plain",
    description: "A tool with no annotations.",
    inputSchema: { type: "object", properties: { n: { type: "integer" } } },
  },
  {
    name: "safe_write",
    description: "Writes, but nothing it does is destructive.",
    inputSchema: { type: "object", properties: {} },
    annotations: { readOnlyHint: false, destructiveHint: false },
  },
];
const page2 = [
  {
    name: "fail",
    description: "Always fails.",
    inputSchema: { type: "object", properties: {} },
    annotations: { readOnlyHint: true },
  },
  {
    name: "slow",
    description: "Sleeps for 10 s.",
    inputSchema: { type: "object", properties: {} },
    annotations: { readOnlyHint: true },
  },
  {
    name: "quit",
    description: "Exits without an answer.",
    inputSchema: { type: "object", properties: {} },
    annotations: { readOnlyHint: true },
  },
  {
    name: "env",
    description: "Tells which variables it can see.",
    inputSchema: { type: "object", properties: {} },
    annotations: { readOnlyHint: true },
  },
  {
    name: "needs_list",
    description: "A required argument of a type Sohi cannot send.",
    inputSchema: {
      type: "object",
      properties: { items: { type: "array" } },
      required: ["items"],
    },
    annotations: { readOnlyHint: true },
  },
];

function answer(msg) {
  const { method, params } = msg;
  if (method === "initialize")
    return {
      protocolVersion: "2025-06-18",
      capabilities: { tools: {} },
      serverInfo: { name: "fixture", version: "1" },
    };
  if (method === "tools/list")
    return params?.cursor === "two"
      ? { tools: page2 }
      : { tools: page1, nextCursor: "two" };
  if (method === "tools/call") {
    const args = params.arguments ?? {};
    switch (params.name) {
      case "read-notes":
        return {
          content: [
            { type: "text", text: `notes about ${args.topic}` },
            { type: "image", data: "AAAA", mimeType: "image/png" },
            { type: "text", text: `pid ${process.pid}` },
          ],
        };
      case "plain":
        return text(`plain ${args.n ?? 0}`);
      case "safe_write":
        return text("written");
      case "fail":
        return { content: [{ type: "text", text: "it broke" }], isError: true };
      case "env":
        return text(
          JSON.stringify({
            token: process.env.FIXTURE_TOKEN ?? null,
            manifest: process.env.CARGO_MANIFEST_DIR ?? null,
            home: process.env.HOME ? true : false,
            path: process.env.PATH ? true : false,
          }),
        );
      default:
        throw { code: -32602, message: `Unknown tool ${params.name}` };
    }
  }
  throw { code: -32601, message: "Method not found" };
}

const send = (m) => process.stdout.write(JSON.stringify(m) + "\n");
createInterface({ input: process.stdin }).on("line", async (line) => {
  const msg = JSON.parse(line);
  if (msg.id === undefined) return; // a notification
  if (msg.method === "initialize" && slowStart)
    await new Promise((r) => setTimeout(r, 3000));
  if (msg.method === "tools/call" && msg.params.name === "slow")
    await new Promise((r) => setTimeout(r, 10000));
  if (msg.method === "tools/call" && msg.params.name === "quit") process.exit(0);
  try {
    send({ jsonrpc: "2.0", id: msg.id, result: answer(msg) });
  } catch (e) {
    send({ jsonrpc: "2.0", id: msg.id, error: e });
  }
});
