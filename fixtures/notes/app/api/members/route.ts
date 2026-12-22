import { db } from "@/db/client";
import * as schema from "@/db/schema";
import { supabase } from "@/lib/supabase";

export async function GET() {
  const found = await db.query.members.findMany();
  await supabase.from("uploads").select("*");
  return Response.json(found);
}

export async function DELETE() {
  await db.delete(schema.members);
  await supabase.from("uploads").delete().eq("id", "1");
  return new Response();
}
