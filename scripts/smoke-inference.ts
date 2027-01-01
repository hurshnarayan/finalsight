import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const dir = await mkdtemp(join(tmpdir(), "finalsight-inference-"));
const prompt = join(dir, "system_prompt.txt");
const promptText = "Use this synthetic prompt.";
const credential = "synthetic-test-credential";
await writeFile(prompt, promptText);

const encoder = new TextEncoder();
const delta = (content: string) => `data: ${JSON.stringify({ choices: [{ delta: { content } }] })}\r\n\r\n`;
let requests = 0;
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    assert.equal(new URL(request.url).pathname, "/v1/chat/completions");
    assert.equal(request.method, "POST");
    assert.equal(request.headers.get("authorization"), `Bearer ${credential}`);
    const parsed = await request.json();
    assert.equal(parsed.model, "fixture-model");
    assert.equal(parsed.temperature, 0.1);
    assert.equal(parsed.stream, true);
    assert.deepEqual(parsed.stream_options, { include_usage: true });
    assert.equal(parsed.messages.length, 2);
    assert.deepEqual(parsed.messages[0], { role: "system", content: promptText });
    assert.equal(parsed.messages[1].role, "user");
    assert.equal(parsed.messages[1].content.length, 2);
    assert.deepEqual(parsed.messages[1].content[0], {
      type: "image_url",
      image_url: { url: "data:image/jpeg;base64,AQID", detail: "high" },
    });
    assert.equal(parsed.messages[1].content[1].type, "text");
    assert.ok(parsed.messages[1].content[1].text.includes("right-hand code editor"));
    const first = ++requests === 1;
    const body = new ReadableStream({
      start(controller) {
        if (first) {
          controller.enqueue(encoder.encode(delta("first")));
          return;
        }
        controller.enqueue(encoder.encode(delta("replacement\n")));
        controller.enqueue(encoder.encode(delta("```cpp\nint main() {}\n```\n")));
        controller.enqueue(encoder.encode('data: {"choices":[],"usage":{"total_tokens":42}}\r\n\r\ndata: [DONE]\r\n\r\n'));
        controller.close();
      },
    });
    return new Response(body, { headers: { "content-type": "text/event-stream" } });
  },
});

try {
  const test = Bun.spawn([
    "cargo", "test", "--locked", "-p", "finalsight-core",
    "inference::tests::live_sse_replaces_the_active_request", "--", "--ignored", "--exact",
  ], {
    stdout: "inherit",
    stderr: "inherit",
    env: { ...process.env, FINALSIGHT_TEST_ENDPOINT: server.url.href, FINALSIGHT_TEST_PROMPT: prompt, FINALSIGHT_API_KEY: credential },
  });
  assert.equal(await test.exited, 0);
  assert.equal(requests, 2);
} finally {
  server.stop(true);
  await rm(dir, { recursive: true, force: true });
}
