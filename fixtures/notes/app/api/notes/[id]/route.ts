import { db } from "@/db/client";
import { auditLog } from "@/db/schema";
import { prisma } from "@/lib/prisma";
import { stripe } from "@/lib/stripe";
import { withUser } from "@/lib/with-user";

export const PATCH = withUser(async () => {
  await stripe.customers.update("one", {});
  return Response.json(await prisma.note.update({ where: { id: "1" }, data: {} }));
});

export const PUT = PATCH;

export async function DELETE() {
  await db.select().from(auditLog).limit(1);
  await prisma.note.delete({ where: { id: "1" } });
  return new Response();
}
