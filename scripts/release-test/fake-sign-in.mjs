// A stand-in for GitHub's sign-in, for registry.mjs. The code a visitor brings back is just the
// name of the person who signed in.
import { createServer } from "node:http";

const people = ["owner", "stranger"];
const repositories = ["acme/calc", "acme/tools", "acme/secret"];
const given = [];
const returned = [];

function answer(method, path, headers, body) {
  if (path === "/tokens") return [200, { given, returned }];
  if (method === "POST" && path === "/login/oauth/access_token") {
    if (body.client_secret !== process.env.SECRET) return [200, { error: "incorrect_client_credentials" }];
    if (!people.includes(body.code)) return [200, { error: "bad_verification_code" }];
    given.push(`token-of-${body.code}-${given.length}`);
    return [200, { access_token: given.at(-1), scope: "", token_type: "bearer" }];
  }
  if (method === "DELETE" && path === "/applications/test-client/token") {
    const app = `Basic ${Buffer.from(`test-client:${process.env.SECRET}`).toString("base64")}`;
    if (headers.authorization !== app) return [401, {}];
    returned.push(body.access_token);
    return [204];
  }
  const token = headers.authorization?.replace("Bearer ", "");
  if (!given.includes(token) || returned.includes(token)) return [401, { message: "Bad credentials" }];
  const person = token.split("-")[2];
  if (path === "/user") return [200, { login: person, id: 1 }];
  const name = repositories.find(repository => path === `/repos/${repository}`);
  if (!name) return [404, { message: "Not Found" }];
  return [200, {
    id: repositories.indexOf(name) + 1, full_name: name, private: name === "acme/secret", owner: { login: "acme" },
    permissions: { admin: person === "owner", push: person === "owner", pull: true },
  }];
}

createServer(async (request, response) => {
  let text = "";
  for await (const part of request) text += part;
  const [status, body] = answer(request.method, request.url, request.headers, text ? JSON.parse(text) : {});
  response.writeHead(status, { "content-type": "application/json" }).end(body && JSON.stringify(body));
}).listen(80);
process.on("SIGTERM", () => process.exit(0));
