import { db } from "@/db/client";
import { auditLog, members } from "@/db/schema";
import { prisma } from "@/lib/prisma";
import { withUser } from "@/lib/with-user";

export const GET = withUser(async () => {
  const notes = await prisma.note.findMany({ include: { tags: true } });
  const names = Array.from(members);
  return Response.json({ notes, names });
});

export const POST = withUser(async (request) => {
  const note = await prisma.$transaction(async (tx) => {
    const note = await tx.note.create({ data: await request.json() });
    await tx.noteTag.createMany({ data: [] });
    return note;
  });
  await db.insert(auditLog).values({ text: "created" });
  return Response.json(note);
});
