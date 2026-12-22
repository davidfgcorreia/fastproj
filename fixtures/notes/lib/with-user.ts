export function withUser(handler: (request: Request) => Promise<Response>) {
  return (request: Request) => handler(request);
}
