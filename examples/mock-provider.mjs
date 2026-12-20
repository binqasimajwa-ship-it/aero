// AERO local demo provider: a tiny OpenAI-compatible server with no API key
// and no cost. Run it with `node examples/mock-provider.mjs`, then in AERO open
// AI Providers -> Custom, set Base URL to http://127.0.0.1:8099/v1, enter any
// non-empty API key (for example `demo-key`), choose a model, Test Connection
// and Save. Ask AERO: "Open Notepad and type hello from AERO".
//
// This is only a test stub for trying the UI and the desktop automation loop
// without an AI provider. Replies are scripted, not real intelligence.

import http from "node:http";

const PORT = Number(process.env.PORT || 8099);
const replies = [
  "I'll open Notepad so I can type the note.\n{\"steps\":[{\"tool\":\"open_app\",\"app\":\"notepad\"},{\"tool\":\"wait\",\"seconds\":1}]}",
  "Notepad is open. Now I'll type the note.\n{\"steps\":[{\"tool\":\"type_text\",\"text\":\"hello from AERO\"},{\"tool\":\"press_keys\",\"keys\":\"enter\"}]}",
  "The note is typed, so I'll mark the task as done.\n{\"tool\":\"finish\",\"message\":\"Opened Notepad and typed hello from AERO.\"}",
];
let replyIndex = 0;

const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (chunk) => (body += chunk));
  req.on("end", () => {
    if (req.method === "GET" && req.url.startsWith("/v1/models")) {
      const payload = JSON.stringify({ object: "list", data: [{ id: "demo-model" }] });
      res.writeHead(200, { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(payload) });
      res.end(payload);
      return;
    }
    if (req.method === "POST" && req.url.startsWith("/v1/chat/completions")) {
      let request;
      try {
        request = JSON.parse(body);
      } catch {
        res.writeHead(400, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ error: { message: "Invalid JSON body." } }));
        return;
      }
      // AERO sends the full agent prompt; the stub just walks through the
      // scripted Notepad demo one step per model turn.
      const reply = replies[Math.min(replyIndex, replies.length - 1)];
      replyIndex += 1;
      const payload = JSON.stringify({
        id: "aero-demo-" + replyIndex,
        object: "chat.completion",
        choices: [{ index: 0, message: { role: "assistant", content: reply }, finish_reason: "stop" }],
      });
      res.writeHead(200, { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(payload) });
      res.end(payload);
      return;
    }
    res.writeHead(404, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: { message: "Not found." } }));
  });
});

server.listen(PORT, "127.0.0.1", () => {
  console.log(`AERO demo provider listening on http://127.0.0.1:${PORT}/v1`);
  console.log("In AERO -> AI Providers -> Custom: Base URL http://127.0.0.1:8099/v1, API key: demo-key, model: demo-model");
  console.log("Then ask AERO: open notepad and type hello from AERO");
});
