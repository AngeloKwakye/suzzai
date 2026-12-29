import { Suzzai, errorHandler, requestHandler } from "@suzzai/node";
import express from "express";

const suzzai = new Suzzai({
  apiKey: process.env.SUZZAI_API_KEY,
  endpoint: process.env.SUZZAI_ENDPOINT ?? "http://localhost:8080",
  service: "example-express",
  release: "1.0.0",
});
suzzai.initialize();

const app = express();
app.use(requestHandler(suzzai));

app.get("/", (_request, response) => {
  response.send("Open /payments/42 to cause an error.");
});

app.get("/payments/:id", (request) => {
  suzzai.setTag("payment", request.params.id);
  throw new Error(
    "Could not reach postgres://shop:not-a-real-password@db/shop",
  );
});

app.use(errorHandler(suzzai));

const server = app.listen(Number(process.env.PORT ?? 3001), () => {
  console.log(`Listening on http://localhost:${server.address().port}`);
});

process.on("SIGTERM", async () => {
  server.close();
  await suzzai.close();
});
